use crate::arguments::{self, ReplacementPaths, VersionView};
pub use crate::context::{LaunchProfile, RuleEnvironment};
pub use crate::error::{PlanError, PlanResult};
use crate::libraries::{
    build_classpath, merge_libraries, resolve_library, resolve_native_classifier, ClasspathEntry,
    LibraryUrlPolicy,
};
use crate::values::{
    args_array, get_bool, get_java_major, get_str, get_str_opt, has_own_client, legacy_java_major,
    offline_uuid, safe_name,
};
use serde::{de, Deserialize, Deserializer};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoaderKind {
    Standard,
    Forge,
    NeoForge,
    Fabric,
    Quilt,
}

impl LoaderKind {
    /// JVM for running this loader line's client installer processors.
    /// Keep unlisted lines available through an explicit installer Java path.
    pub fn installer_java_major(self, version: &str) -> Option<i32> {
        let mut parts = version.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        // Forge support FAQ (topic 125488) and the NeoForge 20.5 release notes
        // and installation guide identify the Java for these installer lines.
        match self {
            Self::Forge => match major {
                1..=36 => Some(8),
                37 => Some(16),
                38..=49 => Some(17),
                50..=61 => Some(21),
                62 => Some(25),
                _ => None,
            },
            Self::NeoForge => match (major, parts.next()?.parse::<u32>().ok()?) {
                (20, 2..=4) => Some(17),
                (20, 5..=6) | (21, 0..=11) => Some(21),
                (26, 1) => Some(25),
                _ => None,
            },
            _ => None,
        }
    }
}

impl fmt::Display for LoaderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            LoaderKind::Standard => "standard",
            LoaderKind::Forge => "forge",
            LoaderKind::NeoForge => "neoforge",
            LoaderKind::Fabric => "fabric",
            LoaderKind::Quilt => "quilt",
        };
        f.write_str(text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumPolicy {
    RequireDeclared,
    AllowMavenSidecar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoaderSelection {
    Auto,
    Explicit(LoaderKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetRoot {
    GameDir,
    LibrariesDir,
    AssetsDir,
    CacheDir,
    NativesDir,
}

pub use crate::values::SafeRelativePath;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallTarget {
    pub root: TargetRoot,
    pub relative: SafeRelativePath,
}

impl InstallTarget {
    pub fn new(root: TargetRoot, relative: impl AsRef<str>) -> Result<Self, PlanError> {
        Ok(Self {
            root,
            relative: SafeRelativePath::parse(relative)?,
        })
    }

    pub fn resolve(&self, layout: &PlanLayout) -> PathBuf {
        self.relative.join_to(layout.root_path(self.root))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRole {
    ClientJar,
    Library,
    NativeArchive,
    AssetIndex,
    AssetObject,
    /// A local path required by a legacy layout, not another remote object.
    AssetMapping,
    LoggingConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadSource {
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksumRef {
    Sha1 { hex: String },
    MavenSidecarSha1 { sidecar_url: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub role: FileRole,
    pub target: InstallTarget,
    pub sources: Vec<DownloadSource>,
    pub checksum: ChecksumRef,
    pub size: Option<u64>,
}

impl PlannedFile {
    pub fn path(&self, layout: &PlanLayout) -> PathBuf {
        self.target.resolve(layout)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativePlan {
    pub archive: PlannedFile,
    pub extract_to: PathBuf,
    pub excludes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggingPlan {
    pub file: PlannedFile,
    pub argument: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetIndexPlan {
    pub id: String,
    pub file: PlannedFile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetLayout {
    Objects,
    Virtual { assets_id: String },
    MapToResources,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetObject {
    pub sha1: [u8; 20],
    pub size: Option<u64>,
    pub virtual_path: String,
}

impl AssetObject {
    pub fn hash_hex(&self) -> String {
        hex::encode(self.sha1)
    }

    fn object_path(hash: &str) -> String {
        format!("objects/{}/{hash}", &hash[..2])
    }

    pub fn relative_path(&self) -> String {
        Self::object_path(&self.hash_hex())
    }

    pub fn download_url(&self, base_url: Option<&str>) -> String {
        Self::url(&self.hash_hex(), base_url)
    }

    fn url(hash: &str, base_url: Option<&str>) -> String {
        let base = base_url
            .unwrap_or("https://resources.download.minecraft.net")
            .trim_end_matches('/');
        format!("{base}/{}/{hash}", &hash[..2])
    }

    pub fn planned_file(&self, base_url: Option<&str>) -> PlannedFile {
        let hash = self.hash_hex();
        let target = InstallTarget::new(TargetRoot::AssetsDir, Self::object_path(&hash))
            .expect("fixed-length hexadecimal digest makes a safe asset target");
        let url = Self::url(&hash, base_url);
        PlannedFile {
            role: FileRole::AssetObject,
            target,
            sources: vec![DownloadSource { url }],
            checksum: ChecksumRef::Sha1 { hex: hash },
            size: self.size,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetPlan {
    pub layout: AssetLayout,
    pub objects: Vec<AssetObject>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanIdentity {
    pub id: String,
    pub folder: String,
    pub main_class: String,
    pub version_type: String,
    pub jar_id: String,
    pub assets_index: String,
    pub loader: LoaderKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRequirement {
    pub major: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanLayout {
    pub game_dir: PathBuf,
    pub root_game_dir: PathBuf,
    pub instance_dir: PathBuf,
    pub libraries_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub natives_dir: PathBuf,
}

impl PlanLayout {
    pub fn root_path(&self, root: TargetRoot) -> &Path {
        match root {
            TargetRoot::GameDir => &self.root_game_dir,
            TargetRoot::LibrariesDir => &self.libraries_dir,
            TargetRoot::AssetsDir => &self.assets_dir,
            TargetRoot::CacheDir => &self.cache_dir,
            TargetRoot::NativesDir => &self.natives_dir,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanWarning {
    LoaderDetected(LoaderKind),
    MissingAssetIndex { id: String },
    MissingAssetObjects,
    InvalidAssetHash { path: String, hash: String },
    MissingLibraryUrl { name: String },
    ExternalAssets(PathBuf),
}

#[derive(Clone)]
pub struct InstallPlan {
    pub identity: PlanIdentity,
    pub java: JavaRequirement,
    pub layout: PlanLayout,
    pub client: PlannedFile,
    pub libraries: Vec<PlannedFile>,
    pub natives: Vec<NativePlan>,
    pub asset_index: Option<AssetIndexPlan>,
    pub assets: AssetPlan,
    pub logging: Option<LoggingPlan>,
    pub classpath: Vec<PathBuf>,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub warnings: Vec<PlanWarning>,
}

impl std::fmt::Debug for InstallPlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InstallPlan")
            .field("identity", &self.identity)
            .field("java", &self.java)
            .field("layout", &self.layout)
            .field("client", &self.client)
            .field("libraries", &self.libraries)
            .field("natives", &self.natives)
            .field("asset_index", &self.asset_index)
            .field("assets", &self.assets)
            .field("logging", &self.logging)
            .field("classpath", &self.classpath)
            .field(
                "jvm_args",
                &format!("<{} arguments redacted>", self.jvm_args.len()),
            )
            .field(
                "game_args",
                &format!("<{} arguments redacted>", self.game_args.len()),
            )
            .field("warnings", &self.warnings)
            .finish()
    }
}

impl InstallPlan {
    pub fn classpath_string(&self) -> String {
        self.classpath
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn download_files(&self) -> impl Iterator<Item = std::borrow::Cow<'_, PlannedFile>> {
        use std::borrow::Cow;
        let mut seen = HashSet::new();
        std::iter::once(&self.client)
            .chain(&self.libraries)
            .chain(self.natives.iter().map(|n| &n.archive))
            .chain(self.asset_index.iter().map(|i| &i.file))
            .map(Cow::Borrowed)
            .chain(
                self.assets
                    .objects
                    .iter()
                    .map(|a| Cow::Owned(a.planned_file(None))),
            )
            .chain(self.logging.iter().map(|l| Cow::Borrowed(&l.file)))
            .filter(move |file| {
                seen.insert((
                    file.target.root,
                    file.target.relative.as_str().to_lowercase(),
                ))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanPaths {
    pub game_dir: PathBuf,
    pub home_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl PlanPaths {
    pub fn new(game_dir: impl Into<PathBuf>, home_dir: impl Into<PathBuf>) -> Self {
        Self {
            game_dir: game_dir.into(),
            home_dir: home_dir.into(),
            temp_dir: std::env::temp_dir(),
        }
    }

    pub fn with_temp_dir(mut self, temp_dir: impl Into<PathBuf>) -> Self {
        self.temp_dir = temp_dir.into();
        self
    }
}

#[derive(Debug, Clone)]
pub struct InstallRequest {
    pub root_id: String,
    pub environment: RuleEnvironment,
    pub paths: PlanPaths,
    pub instance: InstanceOverrides,
    pub checksum_policy: ChecksumPolicy,
    pub loader: LoaderSelection,
    pub launch: LaunchProfile,
}

#[derive(Debug, Clone, Default)]
pub struct InstanceOverrides {
    pub isolation: bool,
    pub java_major: Option<i32>,
    pub extra_jvm: Vec<String>,
    pub extra_game: Vec<String>,
    pub memory_mb: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct VersionDocument {
    pub id: String,
    pub json: Value,
}

#[derive(Debug, Clone, Default)]
pub struct VersionGraph {
    documents: BTreeMap<String, VersionDocument>,
    asset_indexes: BTreeMap<String, Value>,
}

impl VersionGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, id: impl Into<String>, json: Value) -> Result<(), PlanError> {
        let id = id.into();
        if id.is_empty() {
            return Err(PlanError::InvalidVersion {
                id,
                reason: "版本 id 为空".to_string(),
            });
        }
        if let Some(declared) = json.get("id").and_then(Value::as_str) {
            if declared != id {
                return Err(PlanError::InvalidVersion {
                    id,
                    reason: format!("JSON id 为 {declared}"),
                });
            }
        }
        self.documents
            .insert(id.clone(), VersionDocument { id, json });
        Ok(())
    }

    pub fn insert_document(&mut self, document: VersionDocument) {
        self.documents.insert(document.id.clone(), document);
    }

    pub fn get(&self, id: &str) -> Option<&VersionDocument> {
        self.documents.get(id)
    }

    /// Registers a downloaded asset index so the plan can enumerate its objects
    /// without doing any I/O itself.
    pub fn insert_asset_index(
        &mut self,
        id: impl Into<String>,
        json: Value,
    ) -> Result<(), PlanError> {
        let id = id.into();
        if id.is_empty() {
            return Err(PlanError::InvalidVersion {
                id,
                reason: "资源索引 id 为空".to_string(),
            });
        }
        self.asset_indexes.insert(id, json);
        Ok(())
    }

    pub fn asset_index(&self, id: &str) -> Option<&Value> {
        self.asset_indexes.get(id)
    }

    pub fn chain(&self, root_id: &str) -> Result<Vec<&VersionDocument>, PlanError> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        let mut current = root_id.to_string();
        loop {
            if !seen.insert(current.clone()) {
                return Err(PlanError::InheritanceCycle(current));
            }
            if result.len() >= 16 {
                return Err(PlanError::InheritanceTooDeep(root_id.to_string()));
            }
            let document = self
                .documents
                .get(&current)
                .ok_or_else(|| PlanError::UnknownVersion(current.clone()))?;
            result.push(document);
            let next = document
                .json
                .get("inheritsFrom")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if next.is_empty() {
                break;
            }
            current = next.to_string();
        }
        Ok(result)
    }
}

/// ARCH-BOUNDARY(adapter): Describe version/loader differences as plans and
/// capabilities. Do not perform downloads, mutate instances, or register tasks here.
pub trait LoaderAdapter {
    fn kind(&self) -> LoaderKind;

    /// A built-in detector can share the already collected class/library names.
    /// Other adapters inspect the original documents through detect.
    fn detects_metadata(&self, _metadata: &str) -> Option<bool> {
        None
    }

    fn detect(&self, documents: &[&VersionDocument]) -> bool {
        self.detects_metadata(&loader_metadata(documents))
            .unwrap_or(false)
    }

    fn merge(
        &self,
        parent: Option<&MergedVersion>,
        child: &VersionDocument,
        environment: &RuleEnvironment,
    ) -> Result<MergedVersion, PlanError> {
        merge_standard(parent, child, environment)
    }

    fn adapt_plan(&self, _plan: &mut InstallPlan) {}
}

pub struct StandardLoaderAdapter;
pub struct ForgeAdapter;
pub struct NeoForgeAdapter;
pub struct FabricAdapter;
pub struct QuiltAdapter;

pub struct LoaderRegistry {
    adapters: Vec<Box<dyn LoaderAdapter + Send + Sync>>,
    fallback: StandardLoaderAdapter,
}

impl Default for LoaderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl LoaderRegistry {
    pub fn new() -> Self {
        Self {
            adapters: vec![
                Box::new(ForgeAdapter),
                Box::new(NeoForgeAdapter),
                Box::new(FabricAdapter),
                Box::new(QuiltAdapter),
            ],
            fallback: StandardLoaderAdapter,
        }
    }

    /// The loader kinds this build can detect, in selection order. The catalog
    /// reports its coverage from this list instead of hardcoding a component
    /// whitelist: registering a new adapter here extends the catalog without
    /// changing the contract or adding a second registry.
    pub fn kinds(&self) -> Vec<LoaderKind> {
        self.adapters.iter().map(|adapter| adapter.kind()).collect()
    }

    pub fn select(&self, documents: &[&VersionDocument]) -> &dyn LoaderAdapter {
        let metadata = loader_metadata(documents);
        for adapter in &self.adapters {
            if adapter
                .detects_metadata(&metadata)
                .unwrap_or_else(|| adapter.detect(documents))
            {
                return adapter.as_ref();
            }
        }
        &self.fallback
    }

    fn by_kind(&self, kind: LoaderKind) -> &dyn LoaderAdapter {
        self.adapters
            .iter()
            .find(|adapter| adapter.kind() == kind)
            .map_or(&self.fallback, |adapter| adapter.as_ref())
    }
}

impl LoaderAdapter for StandardLoaderAdapter {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Standard
    }

    fn detects_metadata(&self, _metadata: &str) -> Option<bool> {
        Some(false)
    }
}

fn loader_metadata(documents: &[&VersionDocument]) -> String {
    let mut text = String::new();
    for document in documents {
        if let Some(main) = document.json.get("mainClass").and_then(Value::as_str) {
            text.push_str(main);
            text.push('\n');
        }
        if let Some(libs) = document.json.get("libraries").and_then(Value::as_array) {
            for name in libs
                .iter()
                .filter_map(|lib| lib.get("name").and_then(Value::as_str))
            {
                text.push_str(name);
                text.push('\n');
            }
        }
    }
    text.to_lowercase()
}

impl LoaderAdapter for ForgeAdapter {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Forge
    }

    fn detects_metadata(&self, text: &str) -> Option<bool> {
        Some(
            !text.contains("net.neoforged")
                && (text.contains("net.minecraftforge:forge")
                    || text.contains("forgeclient")
                    || text.contains("cpw.mods.bootstraplauncher")),
        )
    }

    fn adapt_plan(&self, plan: &mut InstallPlan) {
        plan.warnings
            .push(PlanWarning::LoaderDetected(LoaderKind::Forge));
    }
}

impl LoaderAdapter for NeoForgeAdapter {
    fn kind(&self) -> LoaderKind {
        LoaderKind::NeoForge
    }

    fn detects_metadata(&self, text: &str) -> Option<bool> {
        Some(text.contains("net.neoforged"))
    }

    fn adapt_plan(&self, plan: &mut InstallPlan) {
        plan.warnings
            .push(PlanWarning::LoaderDetected(LoaderKind::NeoForge));
    }
}

impl LoaderAdapter for FabricAdapter {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Fabric
    }

    fn detects_metadata(&self, text: &str) -> Option<bool> {
        Some(text.contains("net.fabricmc"))
    }

    fn adapt_plan(&self, plan: &mut InstallPlan) {
        plan.warnings
            .push(PlanWarning::LoaderDetected(LoaderKind::Fabric));
    }
}

impl LoaderAdapter for QuiltAdapter {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Quilt
    }

    fn detects_metadata(&self, text: &str) -> Option<bool> {
        Some(text.contains("org.quiltmc"))
    }

    fn adapt_plan(&self, plan: &mut InstallPlan) {
        plan.warnings
            .push(PlanWarning::LoaderDetected(LoaderKind::Quilt));
    }
}

#[derive(Debug, Clone)]
pub struct MergedVersion {
    pub id: String,
    pub main_class: String,
    pub assets: String,
    pub version_type: String,
    pub release_time: String,
    pub jar_id: String,
    pub minecraft_arguments: String,
    pub java_major: i32,
    pub compatible_java_majors: Vec<i32>,
    pub libraries: Vec<ParsedLibrary>,
    pub game_arguments: Vec<Value>,
    pub jvm_arguments: Vec<Value>,
    pub default_user_jvm_arguments: Vec<Value>,
    pub asset_index: Option<Value>,
    pub client: Option<ClientDownload>,
    pub logging: Option<LoggingDownload>,
    pub warnings: Vec<PlanWarning>,
}

#[derive(Debug, Clone)]
pub struct ParsedLibrary {
    pub name: String,
    pub relative_path: String,
    pub url: Option<String>,
    pub maven_base: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub is_native: bool,
    pub native_key: Option<String>,
    pub extract_exclude: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ClientDownload {
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct LoggingDownload {
    pub argument: String,
    pub id: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

/// A standalone version document that can be committed as the instance marker.
///
/// The document has no `inheritsFrom`: parent libraries and arguments are
/// merged into it so a launcher that only knows this file can still resolve the
/// full instance. This function is pure; it performs no I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceDocument {
    pub relative: SafeRelativePath,
    pub json: Value,
}

pub fn resolve_instance_document(
    graph: &VersionGraph,
    request: &InstallRequest,
) -> Result<InstanceDocument, PlanError> {
    let resolved = resolve_install_version(graph, request.clone())?;
    let plan = resolved.plan(None)?;
    build_instance_document(&resolved.chain, &request.root_id, &plan.identity)
}

fn build_instance_document(
    chain: &[&VersionDocument],
    root_id: &str,
    identity: &PlanIdentity,
) -> Result<InstanceDocument, PlanError> {
    let mut merged = Value::Object(serde_json::Map::new());
    for document in chain.iter().rev() {
        merged = merge_instance_documents(&merged, &document.json);
    }
    let object = merged
        .as_object_mut()
        .ok_or_else(|| PlanError::InvalidVersion {
            id: root_id.to_owned(),
            reason: "版本 JSON 不是对象".to_string(),
        })?;
    object.remove("inheritsFrom");
    object.insert("id".to_string(), Value::String(root_id.to_owned()));
    object.insert(
        "jar".to_string(),
        Value::String(safe_name(&identity.jar_id)),
    );
    if !object.contains_key("mainClass") && !identity.main_class.is_empty() {
        object.insert(
            "mainClass".to_string(),
            Value::String(identity.main_class.clone()),
        );
    }
    if !object.contains_key("assets") && !identity.assets_index.is_empty() {
        object.insert(
            "assets".to_string(),
            Value::String(identity.assets_index.clone()),
        );
    }
    if !object.contains_key("type") && !identity.version_type.is_empty() {
        object.insert(
            "type".to_string(),
            Value::String(identity.version_type.clone()),
        );
    }

    let folder = safe_name(root_id);
    let relative = SafeRelativePath::parse(format!("versions/{folder}/{folder}.json"))?;
    Ok(InstanceDocument {
        relative,
        json: merged,
    })
}

fn merge_instance_documents(parent: &Value, child: &Value) -> Value {
    let (Some(parent), Some(child)) = (parent.as_object(), child.as_object()) else {
        return child.clone();
    };
    let mut merged = child.clone();
    for (key, value) in parent {
        if merged.get(key).is_none() {
            merged.insert(key.clone(), value.clone());
        }
    }

    if let Some(libraries) = merge_instance_libraries(
        parent.get("libraries").and_then(Value::as_array),
        child.get("libraries").and_then(Value::as_array),
    ) {
        merged.insert("libraries".to_string(), Value::Array(libraries));
    }

    if let Some(arguments) =
        merge_instance_arguments(parent.get("arguments"), child.get("arguments"))
    {
        merged.insert("arguments".to_string(), arguments);
    }

    if let Some(downloads) = merge_instance_object(parent.get("downloads"), child.get("downloads"))
    {
        merged.insert("downloads".to_string(), downloads);
    }
    if let Some(logging) = merge_instance_object(parent.get("logging"), child.get("logging")) {
        merged.insert("logging".to_string(), logging);
    }
    if let Some(index) = merge_instance_object(parent.get("assetIndex"), child.get("assetIndex")) {
        merged.insert("assetIndex".to_string(), index);
    }
    if let Some(java) = merge_instance_object(parent.get("javaVersion"), child.get("javaVersion")) {
        merged.insert("javaVersion".to_string(), java);
    }

    let child_legacy = child
        .get("minecraftArguments")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    if child_legacy.is_none() {
        if let Some(value) = parent.get("minecraftArguments") {
            merged.insert("minecraftArguments".to_string(), value.clone());
        }
    }
    Value::Object(merged)
}

fn merge_instance_object(parent: Option<&Value>, child: Option<&Value>) -> Option<Value> {
    match (
        parent.and_then(Value::as_object),
        child.and_then(Value::as_object),
    ) {
        (Some(parent), Some(child)) => {
            let mut merged = parent.clone();
            for (key, value) in child {
                merged.insert(key.clone(), value.clone());
            }
            Some(Value::Object(merged))
        }
        (Some(parent), None) => Some(Value::Object(parent.clone())),
        (None, Some(child)) => Some(Value::Object(child.clone())),
        (None, None) => None,
    }
}

fn merge_instance_arguments(parent: Option<&Value>, child: Option<&Value>) -> Option<Value> {
    let (Some(parent), Some(child)) = (
        parent.and_then(Value::as_object),
        child.and_then(Value::as_object),
    ) else {
        return child.or(parent).cloned();
    };
    let mut merged = parent.clone();
    for (key, value) in child {
        if matches!(key.as_str(), "game" | "jvm" | "default-user-jvm") {
            let mut list = parent
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            list.extend(value.as_array().cloned().unwrap_or_default());
            merged.insert(key.clone(), Value::Array(list));
        } else {
            merged.insert(key.clone(), value.clone());
        }
    }
    Some(Value::Object(merged))
}

// ARCH(COMPAT-MERGE): raw persisted libraries retain versions/rules; the launch
// view applies replacement keys after rule evaluation. Before new loader
// overrides, prove both views select the same effective artifacts. Do not patch
// CLI/Tauri independently or weaken legacy golden data.
fn merge_instance_libraries(
    parent: Option<&Vec<Value>>,
    child: Option<&Vec<Value>>,
) -> Option<Vec<Value>> {
    if parent.is_none() && child.is_none() {
        return None;
    }
    let mut merged: Vec<Value> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for library in parent
        .into_iter()
        .flatten()
        .chain(child.into_iter().flatten())
    {
        let key = instance_library_key(library);
        if let Some(existing) = index.get(&key).copied() {
            merged[existing] = library.clone();
        } else {
            index.insert(key, merged.len());
            merged.push(library.clone());
        }
    }
    Some(merged)
}

/// 同一条库的判定键：group:artifact:version:classifier[@ext][|native]。
///
/// 版本必须在键里。1.8.9 的版本 JSON 同时列了 lwjgl 2.9.2（只给 macOS）和
/// 2.9.4（给 Windows/Linux）；旧键丢掉版本，合并时 2.9.2 把 2.9.4 覆盖掉，
/// 写出的实例文档只剩 34 条库，Windows 启动缺 lwjgl 类而崩溃。规则差异是
/// 运行期筛掉的，不能靠合并阶段“同组同名即同一条”来隐式取舍。
fn instance_library_key(library: &Value) -> String {
    let name = library.get("name").and_then(Value::as_str).unwrap_or("");
    let (base, extension) = match name.split_once('@') {
        Some((base, extension)) => (base, extension),
        None => (name, ""),
    };
    let parts: Vec<&str> = base.split(':').collect();
    let group = parts.first().copied().unwrap_or("");
    let artifact = parts.get(1).copied().unwrap_or(base);
    let version = parts.get(2).copied().unwrap_or("");
    let classifier = if parts.len() > 3 { parts[3] } else { "" };
    let native = library.get("natives").is_some();
    if name.is_empty() {
        serde_json::to_string(library).unwrap_or_default()
    } else {
        format!(
            "{group}:{artifact}:{version}:{classifier}{}{}",
            if extension.is_empty() {
                String::new()
            } else {
                format!("@{extension}")
            },
            if native { "|native" } else { "|jar" }
        )
    }
}

pub fn resolve_install_plan(
    graph: &VersionGraph,
    request: &InstallRequest,
) -> Result<InstallPlan, PlanError> {
    resolve_install_version(graph, request.clone())?.plan(None)
}

/// Plan transfers for the exact folders an existing version uses at launch.
pub fn resolve_local_repair_plan(
    graph: &VersionGraph,
    request: &InstallRequest,
    client_folder: &str,
    writable_dir: &Path,
) -> Result<InstallPlan, PlanError> {
    let mut resolved = resolve_local_repair_version(graph, request.clone())?;
    resolved.merged.jar_id = client_folder.to_string();
    // Flattened external profiles may retain the client's download entry
    // but only ship the referenced JAR, without its original JSON.
    resolved.finish_repair(writable_dir, graph.get(client_folder))
}

/// The merged version and adapter are shared by layout selection, transfer
/// planning and the committed launch document.
pub struct ResolvedInstallVersion<'graph> {
    graph: &'graph VersionGraph,
    chain: Vec<&'graph VersionDocument>,
    request: InstallRequest,
    registry: LoaderRegistry,
    detected: LoaderKind,
    selected: LoaderKind,
    merged: MergedVersion,
}

impl ResolvedInstallVersion<'_> {
    pub fn client_folder(&self) -> &str {
        &self.merged.jar_id
    }

    pub fn finish_repair(
        mut self,
        writable_dir: &Path,
        client: Option<&VersionDocument>,
    ) -> PlanResult<InstallPlan> {
        if let Some(document) = client {
            self.merged.client = parse_client(&document.json);
        }
        self.plan(Some(writable_dir))
    }

    pub fn version_type(&self) -> &str {
        &self.merged.version_type
    }

    pub fn finish(mut self, isolation: bool) -> Result<(InstallPlan, InstanceDocument), PlanError> {
        self.request.instance.isolation = isolation;
        let plan = self.plan(None)?;
        let document = build_instance_document(&self.chain, &self.request.root_id, &plan.identity)?;
        Ok((plan, document))
    }

    fn plan(&self, repair_dir: Option<&Path>) -> Result<InstallPlan, PlanError> {
        let mut plan = build_plan(
            &self.merged,
            &self.request,
            self.selected,
            self.graph,
            repair_dir,
        )?;
        self.registry.by_kind(self.detected).adapt_plan(&mut plan);
        Ok(plan)
    }
}

pub fn resolve_install_version(
    graph: &VersionGraph,
    request: InstallRequest,
) -> Result<ResolvedInstallVersion<'_>, PlanError> {
    resolve_version_at_layout(graph, request, false)
}

pub fn resolve_local_repair_version(
    graph: &VersionGraph,
    request: InstallRequest,
) -> PlanResult<ResolvedInstallVersion<'_>> {
    resolve_version_at_layout(graph, request, true)
}

fn resolve_version_at_layout(
    graph: &VersionGraph,
    request: InstallRequest,
    local: bool,
) -> PlanResult<ResolvedInstallVersion<'_>> {
    let chain = graph.chain(&request.root_id)?;
    let registry = LoaderRegistry::new();
    let adapter = registry.select(&chain);
    let selected = match request.loader {
        LoaderSelection::Auto => adapter.kind(),
        LoaderSelection::Explicit(kind) => kind,
    };
    if let LoaderSelection::Explicit(kind) = request.loader {
        if adapter.kind() != LoaderKind::Standard && adapter.kind() != kind {
            return Err(PlanError::LoaderConflict(format!(
                "请求 {}，检测到 {}",
                kind,
                adapter.kind()
            )));
        }
    }

    let merged = merge_version_chain(&chain, adapter, &request.environment, local)?;
    if merged.main_class.is_empty() {
        return Err(PlanError::MissingMainClass(merged.id));
    }
    Ok(ResolvedInstallVersion {
        graph,
        chain,
        request,
        detected: adapter.kind(),
        registry,
        selected,
        merged,
    })
}

pub(crate) fn merge_version_chain(
    chain: &[&VersionDocument],
    adapter: &dyn LoaderAdapter,
    environment: &RuleEnvironment,
    external_folder_names: bool,
) -> Result<MergedVersion, PlanError> {
    let mut merged = None;
    for doc in chain.iter().rev() {
        let mut next = adapter.merge(merged.as_ref(), doc, environment)?;
        if external_folder_names
            && get_str(&doc.json, "jar").is_empty()
            && has_own_client(&doc.json)
        {
            next.jar_id.clone_from(&doc.id);
        }
        merged = Some(next);
    }
    merged.ok_or_else(|| PlanError::UnknownVersion(String::new()))
}

pub fn merge_standard(
    parent: Option<&MergedVersion>,
    child: &VersionDocument,
    environment: &RuleEnvironment,
) -> Result<MergedVersion, PlanError> {
    let json = &child.json;
    let (child_libraries, child_warnings) = parse_libraries(json.get("libraries"), environment)?;
    let child_game_arguments = args_array(json.get("arguments"), "game");
    let child_jvm_arguments = args_array(json.get("arguments"), "jvm");
    let child_default_user_jvm = args_array(json.get("arguments"), "default-user-jvm");
    let child_java_major = get_java_major(json);
    let mut merged = MergedVersion {
        id: get_str_opt(json, "id").unwrap_or_else(|| child.id.clone()),
        main_class: get_str(json, "mainClass"),
        assets: get_str(json, "assets"),
        version_type: get_str(json, "type"),
        release_time: get_str(json, "releaseTime"),
        jar_id: child.id.clone(),
        minecraft_arguments: get_str(json, "minecraftArguments"),
        java_major: child_java_major,
        compatible_java_majors: json
            .pointer("/javaVersion/compatibleMajors")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| i32::try_from(v.as_i64()?).ok())
            .filter(|v| *v > 0)
            .collect(),
        libraries: child_libraries.clone(),
        game_arguments: child_game_arguments.clone(),
        jvm_arguments: child_jvm_arguments.clone(),
        default_user_jvm_arguments: child_default_user_jvm.clone(),
        asset_index: json.get("assetIndex").filter(|v| v.is_object()).cloned(),
        client: parse_client(json),
        logging: parse_logging(json),
        warnings: child_warnings.clone(),
    };

    if let Some(parent) = parent {
        let mut warnings = parent.warnings.clone();
        warnings.extend(child_warnings);
        merged.warnings = warnings;
        merged.libraries = merge_libraries(&parent.libraries, &child_libraries);
        merged.game_arguments = parent.game_arguments.clone();
        merged.game_arguments.extend(child_game_arguments);
        merged.jvm_arguments = parent.jvm_arguments.clone();
        merged.jvm_arguments.extend(child_jvm_arguments);
        merged.default_user_jvm_arguments = parent.default_user_jvm_arguments.clone();
        merged
            .default_user_jvm_arguments
            .extend(child_default_user_jvm);

        if merged.main_class.is_empty() {
            merged.main_class = parent.main_class.clone();
        }
        if merged.assets.is_empty() {
            merged.assets = parent.assets.clone();
        }
        if merged.asset_index.is_none() {
            merged.asset_index = parent.asset_index.clone();
        }
        if merged.minecraft_arguments.is_empty() {
            merged.minecraft_arguments = parent.minecraft_arguments.clone();
        }
        if merged.version_type.is_empty() {
            merged.version_type = parent.version_type.clone();
        }
        if merged.release_time.is_empty() {
            merged.release_time = parent.release_time.clone();
        }
        merged.java_major = if child_java_major > 0 {
            child_java_major
        } else {
            merged
                .compatible_java_majors
                .clone_from(&parent.compatible_java_majors);
            parent.java_major
        };

        let jar = get_str(json, "jar");
        merged.jar_id = if !jar.is_empty() {
            jar
        } else if has_own_client(json) {
            merged.id.clone()
        } else {
            parent.jar_id.clone()
        };
        if merged.client.is_none() {
            merged.client = parent.client.clone();
        }
        if merged.logging.is_none() {
            merged.logging = parent.logging.clone();
        }
    } else {
        merged.libraries = merge_libraries(&[], &merged.libraries);
        let jar = get_str(json, "jar");
        merged.jar_id = if !jar.is_empty() {
            jar
        } else if has_own_client(json) {
            merged.id.clone()
        } else {
            child.id.clone()
        };
    }

    if merged.java_major <= 0 {
        if merged.main_class == "com.gtnewhorizons.retrofuturabootstrap.Main"
            && json.get("jar").and_then(Value::as_str) == Some("1.7.10")
            && merged
                .libraries
                .iter()
                .any(|lib| lib.name == "com.github.GTNewHorizons:lwjgl3ify:2.1.16:forgePatches")
        {
            merged.java_major = 25;
            merged.compatible_java_majors = vec![17, 21, 23, 24, 25];
        } else {
            merged.java_major = legacy_java_major(&merged.id);
        }
    }
    if merged.version_type.is_empty() {
        merged.version_type = "release".to_string();
    }
    Ok(merged)
}

fn build_plan(
    merged: &MergedVersion,
    request: &InstallRequest,
    loader: LoaderKind,
    graph: &VersionGraph,
    repair_dir: Option<&Path>,
) -> Result<InstallPlan, PlanError> {
    let folder = request.root_id.as_str();
    let (safe_folder, safe_jar, game_dir) = if let Some(dir) = repair_dir {
        crate::launch::validate_local_version_name(folder)?;
        crate::launch::validate_local_version_name(&merged.jar_id)?;
        (folder.to_string(), merged.jar_id.clone(), dir.to_path_buf())
    } else {
        (
            safe_name(folder),
            safe_name(&merged.jar_id),
            crate::isolation::writable_game_dir(
                &request.paths.game_dir,
                folder,
                request.instance.isolation,
            ),
        )
    };
    let instance_dir = request.paths.game_dir.join("versions").join(&safe_folder);
    let libraries_dir = request.paths.game_dir.join("libraries");
    let assets_dir = request.paths.game_dir.join("assets");
    let cache_dir = request.paths.home_dir.join("cache");
    let natives_dir = cache_dir.join("natives").join(&safe_folder);
    let layout = PlanLayout {
        game_dir,
        root_game_dir: request.paths.game_dir.clone(),
        instance_dir,
        libraries_dir,
        assets_dir,
        cache_dir,
        natives_dir: natives_dir.clone(),
    };

    let client_target = InstallTarget::new(
        TargetRoot::GameDir,
        format!("versions/{safe_jar}/{safe_jar}.jar"),
    )?;
    let client_download = merged
        .client
        .as_ref()
        .ok_or_else(|| PlanError::MissingClientDownload(merged.id.clone()))?;
    let client_checksum = require_sha1(client_download.sha1.as_deref(), "client")?;
    let client = PlannedFile {
        role: FileRole::ClientJar,
        target: client_target,
        sources: vec![DownloadSource {
            url: client_download.url.clone(),
        }],
        checksum: client_checksum,
        size: client_download.size,
    };

    let mut libraries = Vec::new();
    let mut natives = Vec::new();
    for library in &merged.libraries {
        if library.relative_path.is_empty() {
            continue;
        }
        let target =
            InstallTarget::new(TargetRoot::LibrariesDir, &library.relative_path).map_err(|_| {
                PlanError::InvalidLibrary {
                    name: library.name.clone(),
                    reason: "目标路径不安全".to_string(),
                }
            })?;
        // A name-only coordinate may be supplied by a processor or player.
        // It belongs to the ordered classpath without authorizing a transfer.
        let Some(url) = library.url.clone() else {
            continue;
        };
        let checksum = checksum_for_library(library, request.checksum_policy)?;
        let planned = PlannedFile {
            role: if library.is_native {
                FileRole::NativeArchive
            } else {
                FileRole::Library
            },
            target,
            sources: vec![DownloadSource { url }],
            checksum,
            size: library.size,
        };
        if library.is_native {
            natives.push(NativePlan {
                archive: planned,
                extract_to: natives_dir.clone(),
                excludes: library.extract_exclude.clone(),
            });
        } else {
            libraries.push(planned);
        }
    }

    let assets_index = build_asset_index(merged, &layout)?;
    let logging = build_logging(merged)?;
    let (assets, asset_warnings) = match &assets_index {
        Some(index) => match graph.asset_index(&index.id) {
            Some(json) => parse_asset_plan(json, &index.id),
            None => (
                AssetPlan {
                    layout: AssetLayout::Objects,
                    objects: Vec::new(),
                },
                vec![PlanWarning::MissingAssetIndex {
                    id: index.id.clone(),
                }],
            ),
        },
        None => (
            AssetPlan {
                layout: AssetLayout::Objects,
                objects: Vec::new(),
            },
            Vec::new(),
        ),
    };

    let client_path = client.path(&layout);
    let classpath = build_classpath(
        &merged.libraries,
        &layout.libraries_dir,
        &merged.jvm_arguments,
        &client_path,
        None,
    )?;
    let classpath_string = classpath
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(";");
    let launch = build_launch_profile(request);
    let uuid = offline_uuid(&launch.player_name);
    let log_config = logging.as_ref().map(|l| l.file.path(&layout));
    let version = VersionView {
        id: &merged.id,
        version_type: &merged.version_type,
        java_major: merged.java_major,
        jvm_arguments: &merged.jvm_arguments,
        default_user_jvm_arguments: &merged.default_user_jvm_arguments,
        game_arguments: &merged.game_arguments,
        minecraft_arguments: &merged.minecraft_arguments,
        asset_index: merged.asset_index.as_ref(),
        assets: &merged.assets,
    };
    let game_assets = layout
        .assets_dir
        .join("virtual")
        .join(version.assets_index_name());
    let client_path = client.path(&layout);
    let replacements = arguments::build_replacements(
        &version,
        &launch,
        &classpath_string,
        &ReplacementPaths {
            libraries_dir: &layout.libraries_dir,
            natives_dir: &layout.natives_dir,
            pure_directory: layout.cache_dir.parent().unwrap_or(&layout.game_dir),
            game_dir: &layout.game_dir,
            assets_dir: &layout.assets_dir,
            game_assets: &game_assets,
            client_jar: &client_path,
            log_config: log_config.as_deref(),
        },
        &uuid,
    )?;
    let jvm_args = arguments::build_jvm_args(
        &version,
        &launch,
        &replacements,
        &classpath_string,
        &layout.natives_dir,
        &request.paths.temp_dir,
        &request.instance.extra_jvm,
    )?;
    let game_args = arguments::build_game_args(
        &version,
        &launch,
        &replacements,
        &request.instance.extra_game,
    );

    let assets_index_name = assets_index
        .as_ref()
        .map(|i| i.id.clone())
        .unwrap_or_else(|| assets_index_name(merged));

    let mut warnings = merged.warnings.clone();
    warnings.extend(asset_warnings);
    if assets.objects.is_empty() {
        warnings.push(PlanWarning::MissingAssetObjects);
    }

    Ok(InstallPlan {
        identity: PlanIdentity {
            id: merged.id.clone(),
            folder: folder.to_string(),
            main_class: merged.main_class.clone(),
            version_type: merged.version_type.clone(),
            jar_id: merged.jar_id.clone(),
            assets_index: assets_index_name,
            loader,
        },
        java: JavaRequirement {
            major: request.instance.java_major.unwrap_or(merged.java_major),
        },
        layout,
        client,
        libraries,
        natives,
        asset_index: assets_index,
        assets,
        logging,
        classpath,
        jvm_args,
        game_args,
        warnings,
    })
}

fn build_launch_profile(request: &InstallRequest) -> LaunchProfile {
    let mut launch = request.launch.clone();
    if let Some(memory) = request.instance.memory_mb {
        launch.memory_mb = memory;
    }
    launch
}

fn build_asset_index(
    merged: &MergedVersion,
    layout: &PlanLayout,
) -> Result<Option<AssetIndexPlan>, PlanError> {
    let _ = layout;
    let Some(index) = &merged.asset_index else {
        return Ok(None);
    };
    let id = index
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| assets_index_name(merged));
    if id.is_empty() {
        return Ok(None);
    }
    let url = index
        .get("url")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| PlanError::MissingChecksum {
            path: format!("assetIndex:{id}:url"),
        })?;
    let sha1 = index
        .get("sha1")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| PlanError::MissingChecksum {
            path: format!("assetIndex:{id}:sha1"),
        })?;
    let size = index.get("size").and_then(Value::as_u64);
    Ok(Some(AssetIndexPlan {
        id: id.clone(),
        file: PlannedFile {
            role: FileRole::AssetIndex,
            target: InstallTarget::new(
                TargetRoot::AssetsDir,
                format!("indexes/{}.json", safe_name(&id)),
            )?,
            sources: vec![DownloadSource {
                url: url.to_string(),
            }],
            checksum: parse_sha1(sha1, &format!("assetIndex:{id}"))?,
            size,
        },
    }))
}

/// Rebuilds the asset object list after the caller has downloaded the index.
/// This keeps `resolve_install_plan` pure while still allowing a two-phase
/// install (version plan -> fetch index -> asset plan).
pub fn apply_asset_index(plan: &mut InstallPlan, index: &Value) -> Result<(), PlanError> {
    let (assets, warnings) = parse_asset_plan(index, asset_index_id(plan));
    replace_assets(plan, assets, warnings);
    Ok(())
}

/// Decode an already verified asset-index blob directly into the installation
/// plan. The normal wire shape borrows the hashes and moves the path strings.
/// Older or irregular indexes still use the tolerant Value parser.
pub fn apply_asset_index_bytes(
    plan: &mut InstallPlan,
    bytes: &[u8],
) -> Result<(), serde_json::Error> {
    let id = asset_index_id(plan);
    let (assets, warnings) = match serde_json::from_slice::<ObjectOnly<IndexDocument<'_>>>(bytes) {
        Ok(ObjectOnly(document)) => document.into_plan(id),
        Err(_) => {
            let value = serde_json::from_slice(bytes)?;
            parse_asset_plan(&value, id)
        }
    };
    replace_assets(plan, assets, warnings);
    Ok(())
}

fn asset_index_id(plan: &InstallPlan) -> &str {
    plan.asset_index
        .as_ref()
        .map_or(plan.identity.assets_index.as_str(), |index| {
            index.id.as_str()
        })
}

fn replace_assets(plan: &mut InstallPlan, assets: AssetPlan, warnings: Vec<PlanWarning>) {
    plan.assets = assets;
    plan.warnings.retain(|warning| {
        !matches!(
            warning,
            PlanWarning::MissingAssetIndex { .. }
                | PlanWarning::MissingAssetObjects
                | PlanWarning::InvalidAssetHash { .. }
        )
    });
    plan.warnings.extend(warnings);
    if plan.assets.objects.is_empty() {
        plan.warnings.push(PlanWarning::MissingAssetObjects);
    }
}

fn asset_layout(virtual_: bool, map_to_resources: bool, assets_id: &str) -> AssetLayout {
    if virtual_ {
        AssetLayout::Virtual {
            assets_id: assets_id.to_string(),
        }
    } else if map_to_resources {
        AssetLayout::MapToResources
    } else {
        AssetLayout::Objects
    }
}

// Derive alone also interprets JSON arrays as positional structs. On this
// wire path an object (both the document and each entry) must be a JSON map.
struct ObjectOnly<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for ObjectOnly<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for ObjectVisitor<T> {
            type Value = ObjectOnly<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(ObjectOnly)
            }
        }
        deserializer.deserialize_map(ObjectVisitor(std::marker::PhantomData))
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct IndexDocument<'a> {
    #[serde(rename = "virtual")]
    virtual_: bool,
    map_to_resources: bool,
    #[serde(borrow)]
    objects: BTreeMap<String, ObjectOnly<IndexRow<'a>>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct IndexRow<'a> {
    #[serde(borrow)]
    hash: Cow<'a, str>,
    size: Option<u64>,
}

impl IndexDocument<'_> {
    fn into_plan(self, assets_id: &str) -> (AssetPlan, Vec<PlanWarning>) {
        let layout = asset_layout(self.virtual_, self.map_to_resources, assets_id);
        let mut objects = Vec::with_capacity(self.objects.len());
        let mut warnings = Vec::new();
        for (path, ObjectOnly(entry)) in self.objects {
            append_asset(
                &mut objects,
                &mut warnings,
                Cow::Owned(path),
                &entry.hash,
                entry.size,
            );
        }
        (AssetPlan { layout, objects }, warnings)
    }
}

fn parse_asset_plan(index: &Value, assets_id: &str) -> (AssetPlan, Vec<PlanWarning>) {
    let mut warnings = Vec::new();
    let layout = asset_layout(
        get_bool(index, "virtual"),
        get_bool(index, "map_to_resources"),
        assets_id,
    );
    let mut objects = Vec::new();
    if let Some(entries) = index.get("objects").and_then(Value::as_object) {
        for (virtual_path, entry) in entries {
            let Some(hash) = entry.get("hash").and_then(Value::as_str) else {
                continue;
            };
            append_asset(
                &mut objects,
                &mut warnings,
                Cow::Borrowed(virtual_path),
                hash,
                entry.get("size").and_then(Value::as_u64),
            );
        }
    }
    (AssetPlan { layout, objects }, warnings)
}

fn append_asset(
    objects: &mut Vec<AssetObject>,
    warnings: &mut Vec<PlanWarning>,
    virtual_path: Cow<'_, str>,
    hash: &str,
    size: Option<u64>,
) {
    if hash.len() < 2 {
        return;
    }
    let mut sha1 = [0; 20];
    if hex::decode_to_slice(hash, &mut sha1).is_err() {
        warnings.push(PlanWarning::InvalidAssetHash {
            path: virtual_path.into_owned(),
            hash: hash.to_owned(),
        });
    } else {
        objects.push(AssetObject {
            sha1,
            size,
            virtual_path: virtual_path.into_owned(),
        });
    }
}
fn build_logging(merged: &MergedVersion) -> Result<Option<LoggingPlan>, PlanError> {
    let Some(logging) = &merged.logging else {
        return Ok(None);
    };
    let checksum = require_sha1(logging.sha1.as_deref(), "logging")?;
    Ok(Some(LoggingPlan {
        file: PlannedFile {
            role: FileRole::LoggingConfig,
            target: InstallTarget::new(TargetRoot::CacheDir, "log4j2.xml")?,
            sources: vec![DownloadSource {
                url: logging.url.clone(),
            }],
            checksum,
            size: logging.size,
        },
        argument: logging.argument.clone(),
    }))
}

fn checksum_for_library(
    library: &ParsedLibrary,
    policy: ChecksumPolicy,
) -> Result<ChecksumRef, PlanError> {
    if let Some(sha1) = library.sha1.as_deref().filter(|v| !v.is_empty()) {
        return parse_sha1(sha1, &library.name);
    }
    if policy == ChecksumPolicy::AllowMavenSidecar {
        // The policy is chosen by a source that owns a Maven repository for
        // every artifact it declares. Old loader profiles (Fabric 0.14.x) list
        // their whole dependency set with a base URL and no SHA-1 at all, so
        // restricting the sidecar to a few "loader" names would reject a real
        // combination. The sidecar is still a declared checksum: no file is
        // accepted without one.
        let base = if library.maven_base.ends_with('/') {
            library.maven_base.clone()
        } else {
            format!("{}/", library.maven_base)
        };
        return Ok(ChecksumRef::MavenSidecarSha1 {
            sidecar_url: format!("{}{}.sha1", base, library.relative_path),
        });
    }
    Err(PlanError::MissingChecksum {
        path: library.name.clone(),
    })
}

fn require_sha1(value: Option<&str>, path: &str) -> Result<ChecksumRef, PlanError> {
    let value = value
        .filter(|v| !v.is_empty())
        .ok_or_else(|| PlanError::MissingChecksum {
            path: path.to_string(),
        })?;
    parse_sha1(value, path)
}

fn parse_sha1(value: &str, path: &str) -> Result<ChecksumRef, PlanError> {
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(PlanError::InvalidChecksum {
            path: path.to_string(),
            value: value.to_string(),
        });
    }
    Ok(ChecksumRef::Sha1 {
        hex: value.to_ascii_lowercase(),
    })
}

impl ClasspathEntry for ParsedLibrary {
    fn classpath_name(&self) -> &str {
        &self.name
    }

    fn classpath_relative(&self) -> &str {
        &self.relative_path
    }

    fn classpath_is_native(&self) -> bool {
        self.is_native
    }
}

fn assets_index_name(merged: &MergedVersion) -> String {
    crate::values::assets_index_name(merged.asset_index.as_ref(), &merged.assets)
}

fn parse_client(json: &Value) -> Option<ClientDownload> {
    let client = json
        .get("downloads")
        .and_then(|v| v.get("client"))
        .filter(|v| v.is_object())?;
    let url = client
        .get("url")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())?
        .to_string();
    Some(ClientDownload {
        url,
        sha1: get_str_opt(client, "sha1"),
        size: client.get("size").and_then(Value::as_u64),
    })
}

fn parse_logging(json: &Value) -> Option<LoggingDownload> {
    let client = json
        .get("logging")
        .and_then(|v| v.get("client"))
        .filter(|v| v.is_object())?;
    let file = client.get("file").filter(|v| v.is_object())?;
    let url = file
        .get("url")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())?
        .to_string();
    Some(LoggingDownload {
        argument: get_str(client, "argument"),
        id: get_str(file, "id"),
        url,
        sha1: get_str_opt(file, "sha1"),
        size: file.get("size").and_then(Value::as_u64),
    })
}

pub(crate) fn parse_libraries(
    libraries: Option<&Value>,
    context: &RuleEnvironment,
) -> PlanResult<(Vec<ParsedLibrary>, Vec<PlanWarning>)> {
    let Some(array) = libraries.and_then(|v| v.as_array()) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let policy = LibraryUrlPolicy::default();
    let mut result = Vec::new();
    let mut warnings = Vec::new();
    for item in array {
        let Some(resolved) = resolve_library(item, context, &policy)? else {
            continue;
        };
        if !resolved.relative_path.is_empty() {
            if resolved.url.is_none() {
                warnings.push(PlanWarning::MissingLibraryUrl {
                    name: resolved.name.clone(),
                });
            }
            if resolved.has_base_download || resolved.native_key.is_none() {
                result.push(ParsedLibrary {
                    name: resolved.name.clone(),
                    relative_path: resolved.relative_path.clone(),
                    url: resolved.url.clone(),
                    maven_base: resolved.base_url.clone(),
                    sha1: resolved.sha1.clone(),
                    size: resolved.size,
                    is_native: resolved.is_native,
                    native_key: resolved.native_key.clone(),
                    extract_exclude: resolved.extract_exclude.clone(),
                });
            }
        }

        if item
            .get("natives")
            .and_then(|value| value.get("windows"))
            .and_then(Value::as_str)
            .is_some()
        {
            if let Some(native_key) = resolved.native_key.as_deref() {
                if let Some(classifier) = resolve_native_classifier(item, native_key, &policy) {
                    result.push(ParsedLibrary {
                        name: classifier.name,
                        relative_path: classifier.relative_path,
                        url: classifier.url,
                        maven_base: classifier.base_url,
                        sha1: classifier.sha1,
                        size: classifier.size,
                        is_native: true,
                        native_key: classifier.native_key,
                        extract_exclude: classifier.extract_exclude,
                    });
                }
            }
        }
    }
    Ok((result, warnings))
}

impl crate::libraries::MergeableLibrary for ParsedLibrary {
    fn merge_name(&self) -> &str {
        &self.name
    }

    fn merge_relative_path(&self) -> &str {
        &self.relative_path
    }

    fn merge_is_native(&self) -> bool {
        self.is_native
    }

    fn merge_native_key(&self) -> Option<&str> {
        self.native_key.as_deref()
    }
}
