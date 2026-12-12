use crate::arguments::{
    build_game_args, build_jvm_args, build_replacements, ReplacementPaths, VersionView,
};
pub use crate::context::GarbageCollector;
use crate::context::{LaunchProfile, RuleEnvironment};
use crate::error::{PlanError, PlanResult};
use crate::install_plan::{
    merge_version_chain, LoaderRegistry, MergedVersion, VersionDocument, VersionGraph,
};
use crate::libraries::{build_classpath as shared_build_classpath, ClasspathEntry};
use crate::values::{get_str_opt, offline_uuid, read_json, safe_name, SafeRelativePath};
use serde_json::Value;
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LaunchPaths {
    pub game_dir: PathBuf,
    pub root_game_dir: PathBuf,
    pub home_dir: PathBuf,
    pub temp_dir: PathBuf,
    local_writable_dir: Option<PathBuf>,
}

impl LaunchPaths {
    pub fn new(game_dir: impl Into<PathBuf>, home_dir: impl Into<PathBuf>) -> Self {
        let game_dir = game_dir.into();
        Self {
            root_game_dir: game_dir.clone(),
            game_dir,
            home_dir: home_dir.into(),
            temp_dir: std::env::temp_dir(),
            local_writable_dir: None,
        }
    }

    pub fn with_temp_dir(mut self, temp_dir: impl Into<PathBuf>) -> Self {
        self.temp_dir = temp_dir.into();
        self
    }

    /// Installed local versions keep their on-disk folder names and layout.
    pub fn with_local_writable_dir(mut self, writable_dir: impl Into<PathBuf>) -> Self {
        self.local_writable_dir = Some(writable_dir.into());
        self
    }

    fn libraries_dir(&self) -> PathBuf {
        self.game_dir.join("libraries")
    }

    fn version_name<'a>(&self, folder: &'a str) -> PlanResult<Cow<'a, str>> {
        if self.local_writable_dir.is_some() {
            validate_local_version_name(folder)?;
            Ok(Cow::Borrowed(folder))
        } else {
            Ok(Cow::Owned(safe_name(folder)))
        }
    }
}

pub fn local_version_dir(root: &Path, folder: &str) -> PlanResult<PathBuf> {
    validate_local_version_name(folder)?;
    Ok(root.join("versions").join(folder))
}

pub(crate) fn validate_local_version_name(folder: &str) -> PlanResult<()> {
    let path = SafeRelativePath::parse(folder)?;
    if path.as_str().contains('/') {
        return Err(PlanError::UnsafePath {
            value: folder.to_string(),
            reason: "版本目录名只能包含一个路径段".to_string(),
        });
    }
    Ok(())
}

#[derive(Clone)]
pub struct LaunchOptions {
    pub player_name: String,
    /// Same semantics as LaunchProfile: the default is not an explicit 4096 MiB.
    pub memory_mb: i32,
    pub width: i32,
    pub height: i32,
    pub fullscreen: bool,
    pub demo: bool,
    pub server: Option<String>,
    pub auto_join_server: Option<String>,
    pub extra_jvm: Option<String>,
    pub extra_game: Option<String>,
    pub jvm_arguments: Option<Vec<String>>,
    pub game_arguments: Vec<String>,
    pub custom_version_info: Option<String>,
    pub garbage_collector: GarbageCollector,
    pub account_type: String,
    pub access_token: Option<String>,
    pub uuid: Option<String>,
    /// Public Microsoft application id, for argument templates that ask for it
    /// (for example ${clientid} in modern version documents).
    pub client_id: Option<String>,
    /// Xbox user id, when the account chain produced one.
    pub xuid: Option<String>,
    pub java_major_override: i32,
    pub authlib_injector_path: Option<String>,
    pub yggdrasil_api_root: Option<String>,
    /// An explicit version-isolation decision. `None` keeps the legacy
    /// directory heuristic; the application passes `Some` only after it has
    /// resolved the instance's policy, so install and launch share one fact.
    pub isolation: Option<bool>,
}

impl std::fmt::Debug for LaunchOptions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LaunchOptions")
            .field("player_name", &self.player_name)
            .field("memory_mb", &self.memory_mb)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("fullscreen", &self.fullscreen)
            .field("demo", &self.demo)
            .field("server", &self.server)
            .field("extra_jvm", &"<redacted>")
            .field("extra_game", &"<redacted>")
            .field("garbage_collector", &self.garbage_collector)
            .field("account_type", &self.account_type)
            .field("access_token", &"<redacted>")
            .field("uuid", &self.uuid)
            .field("client_id", &self.client_id)
            .field("xuid", &self.xuid)
            .field("java_major_override", &self.java_major_override)
            .field("authlib_injector_path", &self.authlib_injector_path)
            .field("yggdrasil_api_root", &self.yggdrasil_api_root)
            .field("isolation", &self.isolation)
            .finish()
    }
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            player_name: "Steve".to_string(),
            memory_mb: crate::jvm::FALLBACK_BUDGET,
            width: 854,
            height: 480,
            fullscreen: false,
            demo: false,
            server: None,
            auto_join_server: None,
            extra_jvm: None,
            extra_game: None,
            jvm_arguments: None,
            game_arguments: Vec::new(),
            custom_version_info: None,
            garbage_collector: GarbageCollector::Default,
            account_type: "offline".to_string(),
            access_token: None,
            uuid: None,
            client_id: None,
            xuid: None,
            java_major_override: 0,
            authlib_injector_path: None,
            yggdrasil_api_root: None,
            isolation: None,
        }
    }
}

#[derive(Clone)]
pub struct LaunchPlan {
    pub folder: String,
    pub id: String,
    pub main_class: String,
    pub java_major: i32,
    pub compatible_java_majors: Vec<i32>,
    pub isolation: bool,
    pub game_dir: PathBuf,
    pub jar_id: String,
    pub assets_index: String,
    pub classpath: Vec<PathBuf>,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub natives_dir: PathBuf,
    pub native_archives: Vec<LaunchNativeArchive>,
    pub client_jar: PathBuf,
}

impl std::fmt::Debug for LaunchPlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LaunchPlan")
            .field("folder", &self.folder)
            .field("id", &self.id)
            .field("main_class", &self.main_class)
            .field("java_major", &self.java_major)
            .field("isolation", &self.isolation)
            .field("game_dir", &self.game_dir)
            .field("jar_id", &self.jar_id)
            .field("assets_index", &self.assets_index)
            .field("classpath", &self.classpath)
            .field(
                "jvm_args",
                &format!("<{} arguments redacted>", self.jvm_args.len()),
            )
            .field(
                "game_args",
                &format!("<{} arguments redacted>", self.game_args.len()),
            )
            .field("natives_dir", &self.natives_dir)
            .field("client_jar", &self.client_jar)
            .finish()
    }
}

impl LaunchPlan {
    /// BootstrapLauncher filters by filename. A Forge child can inherit the
    /// vanilla JAR even though its version name denotes the Forge profile.
    pub fn resolve_bootstrap_ignore_list(&mut self) {
        if self.main_class != "cpw.mods.bootstraplauncher.BootstrapLauncher" {
            return;
        }
        let version_jar = format!("{}.jar", self.id);
        let client_jar = self
            .client_jar
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        if client_jar == version_jar {
            return;
        }
        for argument in &mut self.jvm_args {
            if let Some(list) = argument.strip_prefix("-DignoreList=") {
                let entries = list
                    .split(',')
                    .map(|entry| {
                        if entry == version_jar {
                            client_jar.as_ref()
                        } else {
                            entry
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                *argument = format!("-DignoreList={entries}");
            }
        }
    }

    /// Drop classpath entries whose jar no longer exists on disk.
    pub fn retain_existing(&mut self) {
        self.classpath.retain(|path| path.exists());
    }

    pub fn classpath_string(&self) -> String {
        self.classpath
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";")
    }
}

#[derive(Debug, Clone)]
pub struct Library {
    pub name: String,
    pub relative_path: String,
    pub url: Option<String>,
    pub sha1: Option<String>,
    pub size: i64,
    pub is_native: bool,
    pub native_key: Option<String>,
    pub extract_exclude: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LaunchNativeArchive {
    pub path: PathBuf,
    pub sha1: Option<String>,
    pub excludes: Vec<String>,
}

/// Resolve the same metadata used by launch without assembling a command.
pub fn resolve_java_requirement(paths: &LaunchPaths, folder: &str) -> PlanResult<(i32, Vec<i32>)> {
    let resolved = installed_version(paths, folder)?;
    Ok((resolved.java_major, resolved.compatible_java_majors))
}

/// Resolve a version folder into a fully-formed launch plan without touching
/// the JDK, network, or filesystem outside the supplied game/home roots.
pub fn resolve_legacy_launch_plan(
    paths: &LaunchPaths,
    folder: &str,
    options: &LaunchOptions,
) -> PlanResult<LaunchPlan> {
    let resolved = installed_version(paths, folder)?;
    if resolved.main_class.is_empty() {
        return Err(PlanError::MissingMainClass(folder.to_string()));
    }
    let folder_name = paths.version_name(folder)?;
    let versions_dir = paths.game_dir.join("versions");
    let game_dir = match (&paths.local_writable_dir, options.isolation) {
        (Some(writable), _) => writable.clone(),
        (None, Some(isolated)) => {
            crate::isolation::writable_game_dir(&paths.game_dir, folder, isolated)
        }
        (None, None) => crate::isolation::detected_writable_game_dir(
            &paths.game_dir,
            &versions_dir.join(folder_name.as_ref()),
        ),
    };
    let isolation = game_dir != paths.game_dir;
    let jar_name = paths.version_name(&resolved.jar_id)?;
    let client_jar = versions_dir
        .join(jar_name.as_ref())
        .join(format!("{jar_name}.jar"));
    let natives_dir = paths
        .home_dir
        .join("cache")
        .join("natives")
        .join(folder_name.as_ref());

    let classpath = shared_build_classpath(
        &resolved.libraries,
        &paths.libraries_dir(),
        &resolved.jvm_arguments,
        &client_jar,
        None,
    )?;
    let classpath_string = classpath
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(";");
    let uuid = offline_uuid(&options.player_name);
    let profile = LaunchProfile {
        player_name: options.player_name.clone(),
        memory_mb: options.memory_mb,
        width: options.width,
        height: options.height,
        fullscreen: options.fullscreen,
        demo: options.demo,
        server: options.server.clone(),
        auto_join_server: options.auto_join_server.clone(),
        extra_jvm: options.extra_jvm.clone(),
        extra_game: options.extra_game.clone(),
        jvm_arguments: options.jvm_arguments.clone(),
        game_arguments: options.game_arguments.clone(),
        custom_version_info: options.custom_version_info.clone(),
        garbage_collector: options.garbage_collector,
        account_type: options.account_type.clone(),
        access_token: options.access_token.clone(),
        uuid: options.uuid.clone(),
        client_id: options.client_id.clone(),
        xuid: options.xuid.clone(),
        authlib_injector_path: options.authlib_injector_path.clone(),
        yggdrasil_api_root: options.yggdrasil_api_root.clone(),
    };
    let assets_dir = paths.root_game_dir.join("assets");
    let assets_index_name = {
        let mut name = resolved
            .asset_index
            .as_ref()
            .and_then(|v| get_str_opt(v, "id"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| resolved.assets.clone());
        if name.is_empty() {
            name = "legacy".to_string();
        }
        name
    };
    let mut game_assets = assets_dir.join("virtual").join(&assets_index_name);
    if !game_assets.is_dir() {
        game_assets = assets_dir.join("virtual").join("legacy");
    }
    let libraries_dir = paths.libraries_dir();
    let native_archives = resolved
        .libraries
        .iter()
        .filter(|library| library.is_native)
        .map(|library| {
            Ok(LaunchNativeArchive {
                path: SafeRelativePath::parse(&library.relative_path)?.join_to(&libraries_dir),
                sha1: library.sha1.clone(),
                excludes: library.extract_exclude.clone(),
            })
        })
        .collect::<PlanResult<Vec<_>>>()?;
    let version = VersionView {
        id: &resolved.id,
        version_type: &resolved.version_type,
        java_major: resolved.java_major,
        jvm_arguments: &resolved.jvm_arguments,
        default_user_jvm_arguments: &resolved.default_user_jvm_arguments,
        game_arguments: &resolved.game_arguments,
        minecraft_arguments: &resolved.minecraft_arguments,
        asset_index: resolved.asset_index.as_ref(),
        assets: &resolved.assets,
    };
    let replacements = build_replacements(
        &version,
        &profile,
        &classpath_string,
        &ReplacementPaths {
            libraries_dir: &libraries_dir,
            natives_dir: &natives_dir,
            pure_directory: &paths.home_dir,
            game_dir: &game_dir,
            assets_dir: &assets_dir,
            game_assets: &game_assets,
            client_jar: &client_jar,
            log_config: None,
        },
        &uuid,
    )?;
    let jvm_args = build_jvm_args(
        &version,
        &profile,
        &replacements,
        &classpath_string,
        &natives_dir,
        &paths.temp_dir,
        &[],
    )?;
    let game_args = build_game_args(&version, &profile, &replacements, &[]);

    let assets_index = resolved
        .asset_index
        .as_ref()
        .and_then(|v| get_str_opt(v, "id"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| resolved.assets.clone());
    let assets_index = if assets_index.is_empty() {
        "legacy".to_string()
    } else {
        assets_index
    };

    Ok(LaunchPlan {
        folder: folder.to_string(),
        id: resolved.id,
        main_class: resolved.main_class,
        java_major: resolved.java_major,
        compatible_java_majors: resolved.compatible_java_majors,
        isolation,
        game_dir,
        jar_id: resolved.jar_id,
        assets_index,
        classpath,
        jvm_args,
        game_args,
        natives_dir,
        native_archives,
        client_jar,
    })
}

fn read_version_document(paths: &LaunchPaths, folder: &str) -> PlanResult<Value> {
    let folder_name = paths.version_name(folder)?;
    let instance_dir = paths.game_dir.join("versions").join(folder_name.as_ref());
    let mut json_path = instance_dir.join(format!("{folder_name}.json"));
    if paths.local_writable_dir.is_none() && !json_path.is_file() {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if instance_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&instance_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("json")
                        && !path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| n.eq_ignore_ascii_case("YLMCL.json"))
                            .unwrap_or(false)
                    {
                        candidates.push(path);
                    }
                }
            }
        }
        candidates.sort();
        json_path = candidates
            .into_iter()
            .next()
            .ok_or_else(|| PlanError::VersionNotFound(folder.to_string()))?;
    }

    read_json(&json_path)
}

fn installed_version(paths: &LaunchPaths, folder: &str) -> PlanResult<MergedVersion> {
    let mut graph = VersionGraph::new();
    let mut name = folder.to_owned();
    // Preserve local folder identities, including imported folders whose JSON declares another id.
    for depth in 0..=8 {
        if graph.get(&name).is_some() {
            return Err(PlanError::InheritanceCycle(name));
        }
        let json = read_version_document(paths, &name)?;
        let parent = json
            .get("inheritsFrom")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        graph.insert_document(VersionDocument { id: name, json });
        if parent.is_empty() {
            break;
        }
        if depth == 8 {
            return Err(PlanError::InheritanceTooDeep(parent));
        }
        name = parent;
    }
    let chain = graph.chain(folder)?;
    let registry = LoaderRegistry::new();
    merge_version_chain(
        &chain,
        registry.select(&chain),
        &RuleEnvironment::default(),
        paths.local_writable_dir.is_some(),
    )
}

/// Build the classpath while treating file existence as an injected fact.
///
/// The planner itself must stay pure (and the golden launch plans are built
/// without a real game directory), so planning uses an unfiltered classpath
/// of declared coordinates. A caller that is about to spawn the game must pass
/// `|path| path.exists()` instead: the legacy launcher only puts a library on
/// the classpath when the jar is actually present, regardless of whether the
/// version document supplied a URL for it.
pub fn build_classpath_with(
    paths: &LaunchPaths,
    libraries: &[Library],
    jvm_arguments: &[Value],
    client_jar: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> Result<Vec<PathBuf>, PlanError> {
    shared_build_classpath(
        libraries.iter(),
        &paths.libraries_dir(),
        jvm_arguments,
        client_jar,
        Some(exists),
    )
}

impl ClasspathEntry for Library {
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

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::install_plan::merge_standard;

    fn jinput_libraries() -> Value {
        serde_json::json!([
            {
                "name": "net.java.jinput:jinput:2.0.5",
                "downloads": {
                    "artifact": {
                        "path": "net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar",
                        "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "size": 1,
                        "url": "https://example.test/jinput-2.0.5.jar"
                    }
                }
            },
            {
                "name": "net.java.jinput:jinput-platform:2.0.5",
                "downloads": {
                    "classifiers": {
                        "natives-windows": {
                            "path": "net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-windows.jar",
                            "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                            "size": 1,
                            "url": "https://example.test/jinput-platform-natives-windows.jar"
                        }
                    }
                },
                "natives": { "windows": "natives-windows" }
            }
        ])
    }

    #[test]
    fn installed_and_transfer_inputs_keep_the_real_native_without_inventing_a_base_jar() {
        let doc = VersionDocument {
            id: "plain".into(),
            json: serde_json::json!({"mainClass":"Main", "libraries": jinput_libraries()}),
        };
        let model = merge_standard(None, &doc, &RuleEnvironment::default()).unwrap();
        let entries: Vec<_> = model
            .libraries
            .iter()
            .map(|l| (l.relative_path.as_str(), l.is_native))
            .collect();
        assert_eq!(entries, [
            ("net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar", false),
            ("net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-windows.jar", true),
        ]);
    }

    #[test]
    fn gtnh_requires_the_matching_bootstrap_jar_and_patch() {
        let mut doc = VersionDocument {
            id: "1.7.10".into(),
            json: serde_json::json!({
                "jar":"1.7.10", "mainClass":"com.gtnewhorizons.retrofuturabootstrap.Main",
                "libraries":[{"name":"com.github.GTNewHorizons:lwjgl3ify:2.1.16:forgePatches"}]
            }),
        };
        let model = merge_standard(None, &doc, &RuleEnvironment::default()).unwrap();
        assert_eq!(
            (model.java_major, model.compatible_java_majors),
            (25, vec![17, 21, 23, 24, 25])
        );
        doc.json["libraries"] = serde_json::json!([]);
        assert_eq!(
            merge_standard(None, &doc, &RuleEnvironment::default())
                .unwrap()
                .java_major,
            8
        );
    }
}
