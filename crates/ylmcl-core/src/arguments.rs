use crate::context::{is_allowed, GarbageCollector, LaunchProfile, RuleEnvironment};
use crate::error::PlanError;
use crate::values::{assets_index_name, path_string};
use serde_json::Value;
use std::path::Path;

/// The version fields argument building needs, independent of whether the
/// caller kept a MergedVersion or a launch Resolved.
pub(crate) struct VersionView<'a> {
    pub id: &'a str,
    pub java_major: i32,
    pub version_type: &'a str,
    pub jvm_arguments: &'a [Value],
    pub default_user_jvm_arguments: &'a [Value],
    pub game_arguments: &'a [Value],
    pub minecraft_arguments: &'a str,
    pub asset_index: Option<&'a Value>,
    pub assets: &'a str,
}

impl VersionView<'_> {
    pub(crate) fn assets_index_name(&self) -> String {
        assets_index_name(self.asset_index, self.assets)
    }
}

/// The paths that feed the placeholder table. Each caller keeps its own
/// notion of pure_directory and game_assets; sharing the table must not merge
/// those decisions.
pub(crate) struct ReplacementPaths<'a> {
    pub libraries_dir: &'a Path,
    pub natives_dir: &'a Path,
    pub pure_directory: &'a Path,
    pub game_dir: &'a Path,
    pub assets_dir: &'a Path,
    pub game_assets: &'a Path,
    pub client_jar: &'a Path,
    pub log_config: Option<&'a Path>,
}

/// The initial heap the launcher adds next to its own -Xmx: half a gigabyte
/// unless the configured maximum is smaller.
const DEFAULT_INITIAL_HEAP_MB: i32 = 512;

pub(crate) fn build_replacements(
    version: &VersionView<'_>,
    launch: &LaunchProfile,
    classpath: &str,
    paths: &ReplacementPaths<'_>,
    offline_uuid: &str,
) -> Result<Vec<(String, String)>, PlanError> {
    let index_name = version.assets_index_name();
    let account_type = launch.account_type.to_lowercase();
    let logged_in = match account_type.as_str() {
        "microsoft" | "littleskin" => true,
        "offline" => false,
        _ => return Err(PlanError::InvalidIdentity {
            account_type,
            reason:
                "unsupported account type; choose explicit offline or a supported online identity"
                    .to_string(),
        }),
    };
    if logged_in {
        for (field, present) in [
            ("access token", launch.access_token.as_deref()),
            ("UUID", launch.uuid.as_deref()),
        ] {
            if !present.is_some_and(|value| !value.is_empty()) {
                return Err(PlanError::InvalidIdentity {
                    account_type,
                    reason: format!("an online identity requires a non-empty {field}; refusing an offline fallback"),
                });
            }
        }
    }
    let auth_uuid = if logged_in {
        launch.uuid.clone().unwrap_or_default()
    } else {
        offline_uuid.to_string()
    };
    let token = if logged_in {
        launch.access_token.clone().unwrap_or_default()
    } else {
        offline_uuid.replace('-', "")
    };
    let user_type = if logged_in {
        if account_type == "microsoft" {
            "msa"
        } else {
            "mojang"
        }
    } else {
        "legacy"
    };

    let mut map: Vec<(String, String)> = Vec::new();
    let mut add = |key: &str, value: String| map.push((key.to_string(), value));
    add("${classpath}", classpath.to_string());
    add("${classpath_separator}", ";".to_string());
    add("${natives_directory}", path_string(paths.natives_dir));
    add("${library_directory}", path_string(paths.libraries_dir));
    add("${libraries_directory}", path_string(paths.libraries_dir));
    add("${pure_directory}", path_string(paths.pure_directory));
    if let Some(log_config) = paths.log_config {
        add("${path}", path_string(log_config));
    }
    add("${game_directory}", path_string(paths.game_dir));
    add("${assets_root}", path_string(paths.assets_dir));
    add("${game_assets}", path_string(paths.game_assets));
    add("${assets_index_name}", index_name);
    add("${auth_player_name}", launch.player_name.clone());
    add("${auth_uuid}", auth_uuid.replace('-', ""));
    add("${auth_access_token}", token.clone());
    add("${access_token}", token.clone());
    add("${auth_session}", token);
    add("${user_type}", user_type.to_string());
    add("${user_properties}", "{}".to_string());
    add("${version_name}", version.id.to_string());
    add(
        "${version_type}",
        launch.custom_version_info.clone().unwrap_or_else(|| {
            if version.version_type.is_empty() {
                "release".to_string()
            } else {
                version.version_type.to_string()
            }
        }),
    );
    add("${launcher_name}", "YLMCL".to_string());
    add("${launcher_version}", "1.0.5-preview".to_string());
    add("${primary_jar}", path_string(paths.client_jar));
    add("${resolution_width}", launch.width.max(320).to_string());
    add("${resolution_height}", launch.height.max(240).to_string());
    add("${clientid}", launch.client_id.clone().unwrap_or_default());
    add("${auth_xuid}", launch.xuid.clone().unwrap_or_default());
    add("${quickPlayPath}", String::new());
    add(
        "${quickPlayMultiplayer}",
        launch
            .auto_join_server
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_string(),
    );
    Ok(map)
}

pub(crate) fn apply(arg: &str, replacements: &[(String, String)]) -> String {
    let mut result = String::with_capacity(arg.len());
    let mut rest = arg;
    while let Some(start) = rest.find("${") {
        result.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find('}') else {
            result.push_str(tail);
            return result;
        };
        let key = &tail[..=end];
        result.push_str(
            replacements
                .iter()
                .find(|(candidate, _)| candidate == key)
                .map(|(_, value)| value.as_str())
                .unwrap_or(key),
        );
        rest = &tail[end + 1..];
    }
    result.push_str(rest);
    result
}

fn append_jvm_arguments(
    args: &mut Vec<String>,
    arguments: &[Value],
    replacements: &[(String, String)],
) {
    let context = RuleEnvironment {
        custom_resolution: true,
        ..Default::default()
    };
    for arg in arguments {
        if let Some(text) = arg.as_str() {
            args.push(apply(text, replacements));
        } else if arg.is_object() {
            if !is_allowed(arg.get("rules"), &context) {
                continue;
            }
            if let Some(value) = arg.get("value") {
                if let Some(text) = value.as_str() {
                    args.push(apply(text, replacements));
                } else if let Some(array) = value.as_array() {
                    for item in array {
                        if let Some(text) = item.as_str() {
                            args.push(apply(text, replacements));
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_jvm_args(
    version: &VersionView<'_>,
    launch: &LaunchProfile,
    replacements: &[(String, String)],
    classpath: &str,
    natives_dir: &Path,
    temp_dir: &Path,
    instance_extra: &[String],
) -> Result<Vec<String>, PlanError> {
    let mut args = Vec::new();

    use crate::jvm::{collector, conflicting_collectors, is_heap};
    // Collect all overrides before choosing any policy. Never let an appended
    // legacy or instance fragment bypass the same rule as the structured UI.
    let mut extra = Vec::new();
    if let Some(tokens) = &launch.jvm_arguments {
        extra.extend(tokens.iter().map(|arg| apply(arg, replacements)));
    }
    for line in launch.extra_jvm.iter().chain(instance_extra) {
        extra.extend(
            split_args(line)
                .iter()
                .map(|part| apply(part, replacements)),
        );
    }
    append_jvm_arguments(&mut args, version.default_user_jvm_arguments, replacements);
    // A custom selector replaces the default collector, not unrelated official
    // tuning. Required version arguments are not silent defaults.
    if extra.iter().any(|s| collector(s).is_some_and(|(_, on)| on)) {
        args.retain(|s| collector(s).is_none());
    }
    append_jvm_arguments(&mut args, version.jvm_arguments, replacements);

    let has_cp = args.iter().any(|a| {
        a == "-cp" || a == "-classpath" || a.starts_with("-cp=") || a.starts_with("-classpath=")
    });
    if !has_cp {
        if !args.iter().any(|a| a.starts_with("-Djava.library.path=")) {
            args.push(format!("-Djava.library.path={}", path_string(natives_dir)));
        }
        args.push("-cp".to_string());
        args.push(classpath.to_string());
    } else {
        for arg in &mut args {
            if arg == "${classpath}" {
                *arg = classpath.to_string();
            }
        }
    }
    args.retain(|a| !a.is_empty());

    if launch.garbage_collector == GarbageCollector::Unspecified {
        args.retain(|s| collector(s).is_none());
    }
    // A user-specified initial heap is a floor, not another upper bound.
    // Do not import a distribution's fixed start size into a managed budget.
    if launch.memory_mb > 0 {
        args.retain(|s| !is_heap(s));
        extra.retain(|s| crate::jvm::max_heap(s).is_none());
        if let Some(initial) = extra.iter().rev().find_map(|a| crate::jvm::initial_heap(a)) {
            if crate::jvm::heap_bytes(initial).map_err(|reason| PlanError::InvalidVersion {
                id: version.id.into(),
                reason,
            })? > (launch.memory_mb as u64) * 1024 * 1024
            {
                return Err(PlanError::InvalidVersion {
                    id: version.id.into(),
                    reason: "自定义初始堆超过内存上限，请降低 -Xms 或提高上限".into(),
                });
            }
        }
        args.push(format!("-Xmx{}M", launch.memory_mb));
        if !extra
            .iter()
            .any(|s| crate::jvm::initial_heap(s).is_some() || s.starts_with("-XX:MinHeapSize="))
        {
            args.push(format!(
                "-Xms{}M",
                launch.memory_mb.min(DEFAULT_INITIAL_HEAP_MB)
            ));
        }
    }
    if !args
        .iter()
        .any(|a| a.starts_with("-Dlog4j2.formatMsgNoLookups="))
    {
        args.push("-Dlog4j2.formatMsgNoLookups=true".to_string());
    }
    if !args
        .iter()
        .any(|a| a.starts_with("-Dminecraft.launcher.brand="))
    {
        args.push("-Dminecraft.launcher.brand=YLMCL".to_string());
    }
    if !args
        .iter()
        .any(|a| a.starts_with("-Dminecraft.launcher.version="))
    {
        args.push("-Dminecraft.launcher.version=1.0.5-preview".to_string());
    }

    if matches!(
        launch.garbage_collector,
        GarbageCollector::StandardG1 | GarbageCollector::GenerationalZgc
    ) {
        let z = launch.garbage_collector == GarbageCollector::GenerationalZgc;
        args.retain(|arg| {
            collector(arg).is_none()
                && (!z || !arg.starts_with("-XX:G1"))
                && (z || !matches!(arg.as_str(), "-XX:+ZGenerational" | "-XX:-ZGenerational"))
        });
        extra.retain(|arg| collector(arg).is_none());
        args.push(if z { "-XX:+UseZGC" } else { "-XX:+UseG1GC" }.to_string());
    } else if conflicting_collectors(args.iter().chain(&extra).map(String::as_str)) {
        return Err(PlanError::ConflictingGc(version.id.to_string()));
    }
    // Preserve the existing launcher default, but never override an explicit
    // negative flag. Smart mode resolves its fallback on the selected VM.
    if launch.garbage_collector == GarbageCollector::Default
        && version.java_major >= 8
        && !args.iter().chain(&extra).any(|s| collector(s).is_some())
    {
        args.push("-XX:+UseG1GC".into());
    }
    args.retain(|a| {
        !a.to_lowercase().starts_with("-djna.tmpdir=")
            && !a.to_lowercase().starts_with("-djava.io.tmpdir=")
    });
    args.push(format!("-Djna.tmpdir={}", path_string(temp_dir)));
    args.push(format!("-Djava.io.tmpdir={}", path_string(temp_dir)));
    if let (Some(authlib), Some(root)) = (
        launch.authlib_injector_path.as_deref(),
        launch.yggdrasil_api_root.as_deref(),
    ) {
        if !authlib.is_empty()
            && !root.is_empty()
            && !args
                .iter()
                .any(|a| a.to_lowercase().contains("authlib-injector"))
        {
            args.push(format!("-javaagent:{authlib}={root}"));
        }
    }
    args.extend(extra);
    Ok(args)
}

pub(crate) fn build_game_args(
    version: &VersionView<'_>,
    launch: &LaunchProfile,
    replacements: &[(String, String)],
    instance_extra: &[String],
) -> Vec<String> {
    let mut list = Vec::new();
    if !version.minecraft_arguments.is_empty() {
        list.extend(split_args(version.minecraft_arguments));
    } else {
        let context = RuleEnvironment {
            custom_resolution: true,
            demo: launch.demo,
            quick_play_multiplayer: launch
                .auto_join_server
                .as_ref()
                .is_some_and(|address| !address.trim().is_empty()),
            ..Default::default()
        };
        for arg in version.game_arguments {
            if let Some(text) = arg.as_str() {
                list.push(text.to_string());
            } else if arg.is_object() {
                if !is_allowed(arg.get("rules"), &context) {
                    continue;
                }
                if let Some(value) = arg.get("value") {
                    if let Some(text) = value.as_str() {
                        list.push(text.to_string());
                    } else if let Some(array) = value.as_array() {
                        for item in array {
                            if let Some(text) = item.as_str() {
                                list.push(text.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    let mut args = Vec::new();
    for item in list {
        let applied = apply(&item, replacements);
        if !applied.is_empty() {
            args.push(applied);
        }
    }

    let get = |key: &str, default: &str| {
        replacements
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| default.to_string())
    };
    let assets_index = get("${assets_index_name}", "legacy");
    let auth_uuid = get("${auth_uuid}", "");
    let auth_token = get("${auth_access_token}", "");
    let user_type = get("${user_type}", "legacy");

    let mut add = |key: &str, value: String| {
        if !args.iter().any(|a| a == key) {
            args.push(key.to_string());
            args.push(value);
        }
    };
    add("--username", launch.player_name.clone());
    add("--version", version.id.to_string());
    add("--gameDir", get("${game_directory}", ""));
    add("--assetsDir", get("${assets_root}", ""));
    add("--assetIndex", assets_index);
    add("--uuid", auth_uuid);
    add("--accessToken", auth_token);
    add("--userType", user_type);
    // Mojang's current argument list decides whether the client consumes this
    // label. Older plans with no game arguments still need the legacy default.
    if version.game_arguments.is_empty() && version.minecraft_arguments.is_empty() {
        add("--versionType", get("${version_type}", "release"));
    }
    if !args.iter().any(|a| a == "--width") {
        args.push("--width".to_string());
        args.push(launch.width.max(320).to_string());
    }
    if !args.iter().any(|a| a == "--height") {
        args.push("--height".to_string());
        args.push(launch.height.max(240).to_string());
    }
    if launch.fullscreen && !args.iter().any(|a| a == "--fullscreen") {
        args.push("--fullscreen".to_string());
    }
    if launch.demo && !args.iter().any(|a| a == "--demo") {
        args.push("--demo".to_string());
    }
    if let Some(server) = launch
        .auto_join_server
        .as_deref()
        .or(launch.server.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !args.iter().any(|a| a == "--server")
            && !args.iter().any(|a| a == "--quickPlayMultiplayer")
        {
            if let Some(pos) = server.rfind(':') {
                if pos > 0 {
                    args.push("--server".to_string());
                    args.push(server[..pos].to_string());
                    args.push("--port".to_string());
                    args.push(server[pos + 1..].to_string());
                } else {
                    args.push("--server".to_string());
                    args.push(server.to_string());
                    args.push("--port".to_string());
                    args.push("25565".to_string());
                }
            } else {
                args.push("--server".to_string());
                args.push(server.to_string());
                args.push("--port".to_string());
                args.push("25565".to_string());
            }
        }
    }
    if let Some(extra) = launch.extra_game.as_deref() {
        for item in split_args(extra) {
            args.push(apply(&item, replacements));
        }
    }
    for item in instance_extra {
        for part in split_args(item) {
            args.push(apply(&part, replacements));
        }
    }
    args.extend(
        launch
            .game_arguments
            .iter()
            .map(|arg| apply(arg, replacements)),
    );
    args
}

pub fn split_args(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    if text.is_empty() {
        return result;
    }
    let mut current = String::new();
    let mut quoted = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && chars[i + 1] == '"' {
            current.push('"');
            i += 2;
            continue;
        }
        if c == '"' {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            if !current.is_empty() {
                result.push(current.clone());
                current.clear();
            }
        } else {
            current.push(c);
        }
        i += 1;
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    fn jvm_args(
        default_user: Vec<Value>,
        jvm: Vec<Value>,
        memory_mb: i32,
    ) -> Result<Vec<String>, PlanError> {
        let version = VersionView {
            id: "26.3",
            java_major: 21,
            version_type: "release",
            jvm_arguments: &jvm,
            default_user_jvm_arguments: &default_user,
            game_arguments: &[],
            minecraft_arguments: "",
            asset_index: None,
            assets: "26",
        };
        let profile = LaunchProfile {
            memory_mb,
            ..Default::default()
        };
        build_jvm_args(
            &version,
            &profile,
            &[],
            "",
            Path::new("C:/game/natives"),
            Path::new("C:/game/temp"),
            &[],
        )
    }

    #[test]
    fn late_overrides_use_the_same_heap_and_gc_rules() {
        let defaults = [json!("-XX:+UseG1GC"), json!("-XX:+UseStringDeduplication")];
        let view = VersionView {
            id: "custom",
            java_major: 17,
            version_type: "release",
            jvm_arguments: &[],
            default_user_jvm_arguments: &defaults,
            game_arguments: &[],
            minecraft_arguments: "",
            asset_index: None,
            assets: "",
        };
        let p = LaunchProfile {
            memory_mb: 2048,
            extra_jvm: Some("-Dkeep=1 -Xmx5G".into()),
            jvm_arguments: Some(vec!["-Xms256M".into()]),
            ..Default::default()
        };
        let assemble = |line: &str| {
            build_jvm_args(
                &view,
                &p,
                &[],
                "cp",
                Path::new("n"),
                Path::new("tmp"),
                &[line.into()],
            )
        };
        let args = assemble("-XX:MaxHeapSize=3G").unwrap();
        assert!(args.contains(&"-XX:+UseG1GC".to_string()));
        assert!(args.contains(&"-XX:+UseStringDeduplication".to_string()));
        assert_eq!(
            args.iter()
                .filter(|a| crate::jvm::is_heap(a))
                .collect::<Vec<_>>(),
            ["-Xmx2048M", "-Xms256M"]
        );
        let args = assemble("-XX:+UseSerialGC").unwrap();
        assert!(!args.contains(&"-XX:+UseG1GC".to_string()));
        assert!(assemble("-XX:+UseSerialGC -XX:+UseParallelGC").is_err());
    }

    #[test]
    fn a_small_memory_limit_never_keeps_a_larger_initial_heap() {
        let args = jvm_args(
            vec![json!("-Xms2G"), json!("-Xmx4G"), json!("-XX:+UseZGC")],
            Vec::new(),
            1024,
        )
        .unwrap();
        assert!(args.iter().any(|arg| arg == "-Xmx1024M"));
        assert!(args.iter().any(|arg| arg == "-Xms512M"));
        assert!(!args.iter().any(|arg| arg == "-Xms2G"));
        assert!(!args.iter().any(|arg| arg == "-Xmx4G"));
        assert_eq!(args.iter().filter(|arg| arg.starts_with("-Xmx")).count(), 1);
        assert_eq!(args.iter().filter(|arg| arg.starts_with("-Xms")).count(), 1);
    }

    #[test]
    fn two_enabled_collectors_are_an_error() {
        let error = jvm_args(
            vec![json!("-XX:+UseZGC")],
            vec![json!("-XX:+UseG1GC")],
            2048,
        )
        .unwrap_err();
        assert_eq!(error, PlanError::ConflictingGc("26.3".to_string()));
    }

    #[test]
    fn a_disabled_collector_flag_is_not_an_enabled_collector() {
        let args = jvm_args(
            vec![json!("-XX:-UseZGC"), json!("-XX:+UseG1GC")],
            Vec::new(),
            2048,
        )
        .unwrap();
        assert!(args.iter().any(|arg| arg == "-XX:+UseG1GC"));
        assert!(!args.iter().any(|arg| arg == "-XX:+UseZGC"));
    }
    #[test]
    fn replacement_values_are_not_evaluated_as_another_placeholder() {
        let replacements = vec![
            (
                "${auth_player_name}".to_string(),
                "${auth_access_token}".to_string(),
            ),
            ("${auth_access_token}".to_string(), "secret".to_string()),
        ];
        assert_eq!(
            apply("${auth_player_name}", &replacements),
            "${auth_access_token}"
        );
    }

    #[test]
    fn server_uses_the_version_quick_play_rule_or_legacy_server_flags() {
        let server = "test.invalid:25570";
        let game_arguments = vec![json!({
            "rules": [{"action": "allow", "features": {"is_quick_play_multiplayer": true}}],
            "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"],
        })];
        let mut version = VersionView {
            id: "test",
            version_type: "release",
            java_major: 17,
            jvm_arguments: &[],
            default_user_jvm_arguments: &[],
            game_arguments: &game_arguments,
            minecraft_arguments: "",
            asset_index: None,
            assets: "",
        };
        let profile = LaunchProfile {
            auto_join_server: Some(server.into()),
            ..Default::default()
        };
        let replacements = vec![("${quickPlayMultiplayer}".into(), server.into())];
        let modern = build_game_args(&version, &profile, &replacements, &[]);
        assert!(modern
            .windows(2)
            .any(|pair| pair == ["--quickPlayMultiplayer", server]));
        assert!(!modern.iter().any(|arg| arg == "--server"));

        version.game_arguments = &[];
        let legacy = build_game_args(&version, &profile, &replacements, &[]);
        assert!(legacy
            .windows(4)
            .any(|args| args == ["--server", "test.invalid", "--port", "25570"]));
    }
}
