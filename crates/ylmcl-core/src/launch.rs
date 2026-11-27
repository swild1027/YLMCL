use crate::arguments::{
    build_game_args, build_jvm_args, build_replacements, ReplacementPaths, VersionView,
};
pub use crate::context::GarbageCollector;
use crate::context::{LaunchProfile, RuleEnvironment};
use crate::error::{PlanError, PlanResult};
use crate::libraries::{
    build_classpath as shared_build_classpath, merge_libraries, resolve_library,
    resolve_native_classifier, ClasspathEntry, LibraryUrlPolicy,
};
use crate::values::{
    args_array, get_java_major, get_str_opt, get_str_or, has_own_client, legacy_java_major,
    offline_uuid, read_json, safe_name, SafeRelativePath,
};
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
            memory_mb: 4096,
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

#[derive(Debug, Clone)]
struct Resolved {
    id: String,
    main_class: String,
    assets: String,
    version_type: String,
    release_time: String,
    jar_id: String,
    minecraft_arguments: String,
    java_major: i32,
    compatible_java_majors: Vec<i32>,
    libraries: Vec<Library>,
    game_arguments: Vec<Value>,
    jvm_arguments: Vec<Value>,
    default_user_jvm_arguments: Vec<Value>,
    asset_index: Option<Value>,
}

/// Resolve the same metadata used by launch without assembling a command.
pub fn resolve_java_requirement(paths: &LaunchPaths, folder: &str) -> PlanResult<(i32, Vec<i32>)> {
    let resolved = resolve_internal(paths, folder, 0)?;
    Ok((resolved.java_major, resolved.compatible_java_majors))
}

fn flattened_gtnh_java(json: &Value, resolved: &Resolved) -> Option<(i32, Vec<i32>)> {
    // The flattened GTNH 2.8.4 profile can lose Prism's compatibleJavaMajors.
    // The upstream bootstrap and exact patch coordinate identify this profile.
    (resolved.main_class == "com.gtnewhorizons.retrofuturabootstrap.Main"
        && json.get("jar").and_then(Value::as_str) == Some("1.7.10")
        && resolved.libraries.iter().any(|library| {
            library.name == "com.github.GTNewHorizons:lwjgl3ify:2.1.16:forgePatches"
        }))
    .then(|| (25, vec![17, 21, 23, 24, 25]))
}

/// Resolve a version folder into a fully-formed launch plan without touching
/// the JDK, network, or filesystem outside the supplied game/home roots.
pub fn resolve_legacy_launch_plan(
    paths: &LaunchPaths,
    folder: &str,
    options: &LaunchOptions,
) -> PlanResult<LaunchPlan> {
    let resolved = resolve_internal(paths, folder, 0)?;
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

    let classpath = build_classpath(paths, &resolved, &client_jar)?;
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
    let replacements = build_replacements(
        &VersionView {
            id: &resolved.id,
            version_type: &resolved.version_type,
            java_major: resolved.java_major,
            jvm_arguments: &resolved.jvm_arguments,
            default_user_jvm_arguments: &resolved.default_user_jvm_arguments,
            game_arguments: &resolved.game_arguments,
            minecraft_arguments: &resolved.minecraft_arguments,
            asset_index: resolved.asset_index.as_ref(),
            assets: &resolved.assets,
        },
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
        &VersionView {
            id: &resolved.id,
            version_type: &resolved.version_type,
            java_major: resolved.java_major,
            jvm_arguments: &resolved.jvm_arguments,
            default_user_jvm_arguments: &resolved.default_user_jvm_arguments,
            game_arguments: &resolved.game_arguments,
            minecraft_arguments: &resolved.minecraft_arguments,
            asset_index: resolved.asset_index.as_ref(),
            assets: &resolved.assets,
        },
        &profile,
        &replacements,
        &classpath_string,
        &natives_dir,
        &paths.temp_dir,
        &[],
    )?;
    let game_args = build_game_args(
        &VersionView {
            id: &resolved.id,
            version_type: &resolved.version_type,
            java_major: resolved.java_major,
            jvm_arguments: &resolved.jvm_arguments,
            default_user_jvm_arguments: &resolved.default_user_jvm_arguments,
            game_arguments: &resolved.game_arguments,
            minecraft_arguments: &resolved.minecraft_arguments,
            asset_index: resolved.asset_index.as_ref(),
            assets: &resolved.assets,
        },
        &profile,
        &replacements,
        &[],
    );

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

fn resolve_internal(paths: &LaunchPaths, folder: &str, depth: usize) -> PlanResult<Resolved> {
    if depth > 8 {
        return Err(PlanError::InheritanceTooDeep(folder.to_string()));
    }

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

    let json = read_json(&json_path)?;
    let inherits_from = get_str_or(&json, "inheritsFrom", "");

    let child_libraries = parse_libraries(json.get("libraries"), &RuleEnvironment::default());
    let child_game_arguments = args_array(json.get("arguments"), "game");
    let child_jvm_arguments = args_array(json.get("arguments"), "jvm");
    let child_default_user_jvm_arguments = args_array(json.get("arguments"), "default-user-jvm");
    let child_java_major = get_java_major(&json);
    let compatible_java_majors = json
        .pointer("/javaVersion/compatibleMajors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|major| i32::try_from(major.as_i64()?).ok())
        .filter(|major| *major > 0)
        .collect();

    let id = get_str_or(&json, "id", folder);
    let own_jar = if paths.local_writable_dir.is_some() {
        folder
    } else {
        &id
    };
    let mut resolved = Resolved {
        id: id.clone(),
        main_class: get_str_or(&json, "mainClass", ""),
        assets: get_str_or(&json, "assets", ""),
        version_type: get_str_or(&json, "type", "release"),
        release_time: get_str_or(&json, "releaseTime", ""),
        jar_id: folder.to_string(),
        minecraft_arguments: get_str_or(&json, "minecraftArguments", ""),
        java_major: child_java_major,
        compatible_java_majors,
        libraries: Vec::new(),
        game_arguments: Vec::new(),
        jvm_arguments: Vec::new(),
        default_user_jvm_arguments: Vec::new(),
        asset_index: json.get("assetIndex").cloned(),
    };

    if !inherits_from.is_empty() {
        {
            let parent = resolve_internal(paths, &inherits_from, depth + 1)?;
            resolved.libraries = merge_libraries(&parent.libraries, &child_libraries);
            resolved.game_arguments = parent.game_arguments.clone();
            resolved.game_arguments.extend(child_game_arguments);
            resolved.jvm_arguments = parent.jvm_arguments.clone();
            resolved.jvm_arguments.extend(child_jvm_arguments);
            resolved.default_user_jvm_arguments = parent.default_user_jvm_arguments.clone();
            resolved
                .default_user_jvm_arguments
                .extend(child_default_user_jvm_arguments);

            if resolved.main_class.is_empty() {
                resolved.main_class = parent.main_class.clone();
            }
            if resolved.assets.is_empty() {
                resolved.assets = parent.assets.clone();
            }
            if resolved.asset_index.is_none() {
                resolved.asset_index = parent.asset_index.clone();
            }
            if resolved.minecraft_arguments.is_empty() {
                resolved.minecraft_arguments = parent.minecraft_arguments.clone();
            }
            if resolved.version_type.is_empty() {
                resolved.version_type = parent.version_type.clone();
            }
            if resolved.release_time.is_empty() {
                resolved.release_time = parent.release_time.clone();
            }
            resolved.java_major = if child_java_major > 0 {
                child_java_major
            } else {
                resolved.compatible_java_majors = parent.compatible_java_majors;
                parent.java_major
            };

            let jar = get_str_or(&json, "jar", "");
            resolved.jar_id = if !jar.is_empty() {
                jar
            } else if has_own_client(&json) {
                own_jar.to_string()
            } else {
                parent.jar_id.clone()
            };
        }
    } else {
        resolved.libraries = child_libraries;
        resolved.game_arguments = child_game_arguments;
        resolved.jvm_arguments = child_jvm_arguments;
        resolved.default_user_jvm_arguments = child_default_user_jvm_arguments;
    }

    if resolved.libraries.is_empty() {
        resolved.libraries = parse_libraries(json.get("libraries"), &RuleEnvironment::default());
    }
    if resolved.java_major <= 0 {
        if let Some((major, compatible)) = flattened_gtnh_java(&json, &resolved) {
            resolved.java_major = major;
            resolved.compatible_java_majors = compatible;
        } else {
            resolved.java_major = legacy_java_major(&resolved.id);
        }
    }

    if inherits_from.is_empty() {
        let jar = get_str_or(&json, "jar", "");
        resolved.jar_id = if !jar.is_empty() {
            jar
        } else if has_own_client(&json) {
            own_jar.to_string()
        } else {
            folder.to_string()
        };
    }

    resolved.libraries = merge_libraries(&[], &resolved.libraries);
    Ok(resolved)
}

impl crate::libraries::MergeableLibrary for Library {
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

pub(crate) fn parse_libraries(
    libraries: Option<&Value>,
    context: &RuleEnvironment,
) -> Vec<Library> {
    let Some(array) = libraries.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let policy = LibraryUrlPolicy::default();
    let mut result = Vec::new();
    for item in array {
        let Some(resolved) = resolve_library(item, context, &policy).ok().flatten() else {
            continue;
        };
        // Keep every entry that names a base artifact or only a Maven
        // coordinate. A classifier-only native item is not a base artifact:
        // its file is represented by the natives branch below, so adding the
        // invented base path here would put a jar that never exists on the
        // classpath. This is why has_base_download is not the gate; the
        // classpath itself checks file existence at launch time.
        let classifier_only_native = !resolved.has_base_download && resolved.native_key.is_some();
        if !resolved.relative_path.is_empty() && !classifier_only_native {
            result.push(Library {
                name: resolved.name.clone(),
                relative_path: resolved.relative_path.clone(),
                url: resolved.url.clone(),
                sha1: resolved.sha1.clone(),
                size: resolved.size.unwrap_or(0) as i64,
                is_native: resolved.is_native,
                native_key: resolved.native_key.clone(),
                extract_exclude: resolved.extract_exclude.clone(),
            });
        }

        if item
            .get("natives")
            .and_then(|value| value.get("windows"))
            .and_then(Value::as_str)
            .is_some()
        {
            if let Some(native_key) = resolved.native_key.as_deref() {
                if let Some(classifier) = resolve_native_classifier(item, native_key, &policy) {
                    result.push(Library {
                        name: classifier.name,
                        relative_path: classifier.relative_path,
                        url: classifier.url,
                        sha1: classifier.sha1,
                        size: classifier.size.unwrap_or(0) as i64,
                        is_native: true,
                        native_key: classifier.native_key,
                        extract_exclude: classifier.extract_exclude,
                    });
                }
            }
        }
    }
    result
}

/// Build the classpath while treating file existence as an injected fact.
///
/// The planner itself must stay pure (and the golden launch plans are built
/// without a real game directory), so [build_classpath] passes a predicate
/// that accepts every path. A caller that is about to spawn the game must pass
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

fn build_classpath(
    paths: &LaunchPaths,
    resolved: &Resolved,
    client_jar: &Path,
) -> Result<Vec<PathBuf>, PlanError> {
    build_classpath_with(
        paths,
        &resolved.libraries,
        &resolved.jvm_arguments,
        client_jar,
        &|_| true,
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

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
mod parity_tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    #[test]
    fn flattened_gtnh_uses_its_prism_java_range_and_a_matching_patch() {
        let document = serde_json::json!({
            "jar": "1.7.10",
            "libraries": [{ "name": "com.github.GTNewHorizons:lwjgl3ify:2.1.16:forgePatches" }]
        });
        let mut profile = resolved_with(parse_libraries(
            document.get("libraries"),
            &RuleEnvironment::default(),
        ));
        profile.main_class = "com.gtnewhorizons.retrofuturabootstrap.Main".into();
        assert_eq!(
            flattened_gtnh_java(&document, &profile),
            Some((25, vec![17, 21, 23, 24, 25]))
        );
        profile.libraries.clear();
        assert_eq!(flattened_gtnh_java(&document, &profile), None);
    }

    fn summaries_install(libraries: Option<&Value>) -> BTreeSet<(String, Option<String>, bool)> {
        let (parsed, _) =
            crate::install_plan::parse_libraries(libraries, &RuleEnvironment::default()).unwrap();
        parsed
            .into_iter()
            .map(|lib| (lib.relative_path, lib.url, lib.is_native))
            .collect()
    }

    fn summaries_launch(libraries: Option<&Value>) -> BTreeSet<(String, Option<String>, bool)> {
        parse_libraries(libraries, &RuleEnvironment::default())
            .into_iter()
            .map(|lib| (lib.relative_path, lib.url, lib.is_native))
            .collect()
    }

    fn resolved_with(libraries: Vec<Library>) -> Resolved {
        Resolved {
            id: "test".to_string(),
            main_class: String::new(),
            assets: String::new(),
            version_type: String::new(),
            release_time: String::new(),
            jar_id: "test".to_string(),
            minecraft_arguments: String::new(),
            java_major: 8,
            compatible_java_majors: Vec::new(),
            libraries,
            game_arguments: Vec::new(),
            jvm_arguments: Vec::new(),
            default_user_jvm_arguments: Vec::new(),
            asset_index: None,
        }
    }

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
    fn name_only_library_enters_the_classpath_only_when_the_file_exists() {
        let libraries = serde_json::json!([
            {"name": "org.scala-lang:scala-library:2.11.1"}
        ]);
        let parsed = parse_libraries(Some(&libraries), &RuleEnvironment::default());
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].relative_path,
            "org/scala-lang/scala-library/2.11.1/scala-library-2.11.1.jar"
        );
        assert_eq!(parsed[0].url, None);
        let paths = LaunchPaths::new("C:/game", "C:/home");
        let resolved = resolved_with(parsed);
        let client_jar = PathBuf::from("C:/game/versions/test/test.jar");

        let present = build_classpath_with(
            &paths,
            &resolved.libraries,
            &resolved.jvm_arguments,
            &client_jar,
            &|_| true,
        )
        .unwrap();
        assert!(present
            .iter()
            .any(|path| path.to_string_lossy().ends_with("scala-library-2.11.1.jar")));

        let absent = build_classpath_with(
            &paths,
            &resolved.libraries,
            &resolved.jvm_arguments,
            &client_jar,
            &|_| false,
        )
        .unwrap();
        assert!(!absent
            .iter()
            .any(|path| path.to_string_lossy().ends_with("scala-library-2.11.1.jar")));
    }

    #[test]
    fn classifier_only_native_is_never_a_classpath_entry_even_when_present() {
        let parsed = parse_libraries(Some(&jinput_libraries()), &RuleEnvironment::default());
        let paths = LaunchPaths::new("C:/game", "C:/home");
        let resolved = resolved_with(parsed);
        let client_jar = PathBuf::from("C:/game/versions/test/test.jar");
        let classpath = build_classpath_with(
            &paths,
            &resolved.libraries,
            &resolved.jvm_arguments,
            &client_jar,
            &|_| true,
        )
        .unwrap();
        assert!(!classpath.iter().any(|path| path
            .to_string_lossy()
            .ends_with("jinput-platform-2.0.5.jar")));
        assert!(classpath
            .iter()
            .any(|path| path.to_string_lossy().ends_with("jinput-2.0.5.jar")));
    }

    #[test]
    fn install_and_launch_resolve_the_same_libraries() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/game/versions");
        let mut checked = 0;
        for entry in fs::read_dir(&root).unwrap() {
            let entry = entry.unwrap();
            if !entry.file_type().unwrap().is_dir() {
                continue;
            }
            for file in fs::read_dir(entry.path()).unwrap() {
                let path = file.unwrap().path();
                if path.extension().and_then(|value| value.to_str()) != Some("json") {
                    continue;
                }
                let json: Value =
                    serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
                let libraries = json.get("libraries");
                assert_eq!(
                    summaries_install(libraries),
                    summaries_launch(libraries),
                    "install/launch disagree for {}",
                    path.display()
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "no fixture version documents were checked");
    }

    #[test]
    fn classifier_only_native_library_is_absent_from_both_classpaths() {
        let libraries = jinput_libraries();
        let install = summaries_install(Some(&libraries));
        let launch = summaries_launch(Some(&libraries));
        assert_eq!(install, launch);
        for set in [&install, &launch] {
            assert!(!set
                .iter()
                .any(|(path, _, _)| path.ends_with("jinput-platform-2.0.5.jar")));
            assert!(set.iter().any(|(path, _, native)| path
                .ends_with("jinput-platform-2.0.5-natives-windows.jar")
                && *native));
        }
    }
}
