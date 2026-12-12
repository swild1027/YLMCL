use crate::values::{get_str, get_str_opt};
use regex::Regex;
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GarbageCollector {
    #[default]
    Default,
    StandardG1,
    GenerationalZgc,
    Smart,
    Unspecified,
}

/// Launch options shared by the installer and the launcher.
#[derive(Clone)]
pub struct LaunchProfile {
    pub player_name: String,
    /// Positive: explicit ceiling; zero: unmanaged; -1: fallback after all user argv.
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
    /// Public Microsoft application id, for argument templates that need it.
    pub client_id: Option<String>,
    /// Xbox user id, when the account chain produced one.
    pub xuid: Option<String>,
    pub authlib_injector_path: Option<String>,
    pub yggdrasil_api_root: Option<String>,
}

impl std::fmt::Debug for LaunchProfile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LaunchProfile")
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
            .field("authlib_injector_path", &self.authlib_injector_path)
            .field("yggdrasil_api_root", &self.yggdrasil_api_root)
            .finish()
    }
}

impl Default for LaunchProfile {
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
            authlib_injector_path: None,
            yggdrasil_api_root: None,
        }
    }
}

/// Values used when evaluating a library or argument rule.
#[derive(Debug, Clone)]
pub struct RuleEnvironment {
    pub os_name: String,
    pub os_arch: String,
    pub os_version: String,
    pub demo: bool,
    pub custom_resolution: bool,
    pub quick_play_supported: bool,
    pub quick_play_singleplayer: bool,
    pub quick_play_multiplayer: bool,
    pub quick_play_realms: bool,
}

impl Default for RuleEnvironment {
    fn default() -> Self {
        Self {
            os_name: "windows".to_string(),
            os_arch: "x64".to_string(),
            os_version: "10.0.22631".to_string(),
            demo: false,
            custom_resolution: false,
            quick_play_supported: false,
            quick_play_singleplayer: false,
            quick_play_multiplayer: false,
            quick_play_realms: false,
        }
    }
}

impl RuleEnvironment {
    pub(crate) fn feature(&self, name: &str) -> bool {
        match name {
            "is_demo_user" => self.demo,
            "has_custom_resolution" => self.custom_resolution,
            "has_quick_plays_support" => self.quick_play_supported,
            "is_quick_play_singleplayer" => self.quick_play_singleplayer,
            "is_quick_play_multiplayer" => self.quick_play_multiplayer,
            "is_quick_play_realms" => self.quick_play_realms,
            _ => false,
        }
    }
}

pub(crate) fn is_allowed(rules: Option<&Value>, context: &RuleEnvironment) -> bool {
    let Some(rules) = rules else {
        return true;
    };
    let Some(array) = rules.as_array() else {
        return true;
    };
    if array.is_empty() {
        return true;
    }
    let mut result = false;
    for rule in array {
        if rule_matches(rule, context) {
            let action = get_str(rule, "action");
            result = action == "allow";
        }
    }
    result
}

fn rule_matches(rule: &Value, context: &RuleEnvironment) -> bool {
    if let Some(os) = rule.get("os").filter(|value| value.is_object()) {
        if let Some(name) = get_str_opt(os, "name") {
            if name != context.os_name {
                return false;
            }
        }
        if let Some(arch) = get_str_opt(os, "arch") {
            if arch != context.os_arch {
                return false;
            }
        }
        if let Some(version) = get_str_opt(os, "version") {
            match Regex::new(&version) {
                Ok(regex) => {
                    if !regex.is_match(&context.os_version) {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        if let Some(range) = os.get("versionRange").filter(|value| value.is_object()) {
            if !version_in_range(&context.os_version, range) {
                return false;
            }
        }
    }
    if let Some(features) = rule.get("features").filter(|value| value.is_object()) {
        if let Some(map) = features.as_object() {
            for (key, value) in map {
                let expected = value.as_bool().unwrap_or(false);
                if context.feature(key) != expected {
                    return false;
                }
            }
        }
    }
    true
}

fn parse_version_components(value: &str) -> Option<Vec<u64>> {
    let mut parts = Vec::new();
    for part in value.trim().split('.') {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        parts.push(part.parse::<u64>().ok()?);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}

fn compare_versions(left: &[u64], right: &[u64]) -> std::cmp::Ordering {
    let length = left.len().max(right.len());
    for index in 0..length {
        let left = left.get(index).copied().unwrap_or(0);
        let right = right.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            std::cmp::Ordering::Equal => {}
            ordering => return ordering,
        }
    }
    std::cmp::Ordering::Equal
}

fn version_in_range(version: &str, range: &Value) -> bool {
    let Some(version) = parse_version_components(version) else {
        return false;
    };
    let min = match range.get("min") {
        Some(value) => {
            let Some(text) = value.as_str() else {
                return false;
            };
            let Some(parts) = parse_version_components(text) else {
                return false;
            };
            Some(parts)
        }
        None => None,
    };
    let max = match range.get("max") {
        Some(value) => {
            let Some(text) = value.as_str() else {
                return false;
            };
            let Some(parts) = parse_version_components(text) else {
                return false;
            };
            Some(parts)
        }
        None => None,
    };
    if let Some(min) = min {
        if compare_versions(&version, &min) == std::cmp::Ordering::Less {
            return false;
        }
    }
    if let Some(max) = max {
        if compare_versions(&version, &max) == std::cmp::Ordering::Greater {
            return false;
        }
    }
    true
}
