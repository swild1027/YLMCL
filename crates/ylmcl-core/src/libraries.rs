use crate::context::{is_allowed, RuleEnvironment};
use crate::error::PlanError;
use crate::values::{get_str, get_str_opt, SafeRelativePath};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The Maven repository used when a version document does not say otherwise.
pub const DEFAULT_MAVEN_BASE: &str = "https://libraries.minecraft.net/";

/// Where a library may be downloaded from.
///
/// default_base_url is the repository every artifact falls back to.
/// url_for_name_prefix lets a mirror describe itself with Maven group
/// prefixes: the first entry whose prefix matches the library name wins over
/// the default. The version document's own url always wins over both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryUrlPolicy {
    pub default_base_url: String,
    pub url_for_name_prefix: Vec<(String, String)>,
}

impl Default for LibraryUrlPolicy {
    fn default() -> Self {
        Self {
            default_base_url: DEFAULT_MAVEN_BASE.to_string(),
            url_for_name_prefix: Vec::new(),
        }
    }
}

impl LibraryUrlPolicy {
    pub fn new(default_base_url: impl Into<String>) -> Self {
        Self {
            default_base_url: default_base_url.into(),
            url_for_name_prefix: Vec::new(),
        }
    }

    fn base_for(&self, name: &str, legacy: Option<&str>) -> String {
        let prefix_base = self
            .url_for_name_prefix
            .iter()
            .find(|(prefix, base)| {
                !prefix.is_empty() && !base.trim().is_empty() && group_prefix_matches(name, prefix)
            })
            .map(|(_, base)| base.clone());
        let chosen = legacy
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or(prefix_base)
            .or_else(|| {
                if self.default_base_url.trim().is_empty() {
                    None
                } else {
                    Some(self.default_base_url.clone())
                }
            })
            .unwrap_or_default();
        if chosen.is_empty() || chosen.ends_with('/') {
            chosen
        } else {
            format!("{chosen}/")
        }
    }
}

/// True when `name` starts with `prefix` on a Maven group boundary.
///
/// A raw starts_with would let "com.example" hijack "com.examples:foo";
/// the character after the prefix must be a separator or the name must end
/// exactly at the prefix.
fn group_prefix_matches(name: &str, prefix: &str) -> bool {
    let Some(rest) = name.strip_prefix(prefix) else {
        return false;
    };
    matches!(rest.chars().next(), None | Some(':') | Some('.'))
}

/// One library file as understood by both the install planner and the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLibrary {
    pub name: String,
    pub relative_path: String,
    pub url: Option<String>,
    /// Normalised repository base used for Maven sidecar checksums.
    pub base_url: String,
    /// False for the classifier-only form of old-style native libraries: the
    /// item names a base artifact but has no downloads.artifact entry of its
    /// own, so callers must not invent one.
    pub has_base_download: bool,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub is_native: bool,
    pub native_key: Option<String>,
    pub extract_exclude: Vec<String>,
}

// Minecraft profiles use both Maven classifiers and standalone platform JARs
// (artifact-natives-OS[-arch]:version). Never infer the target from the
// version string or from an unrelated substring of the group name.
fn native_target(name: &str) -> Option<&str> {
    let mut parts = name.split('@').next()?.split(':');
    parts.next()?;
    let artifact = parts.next()?;
    parts.next()?;
    let target = match parts.next() {
        Some(classifier) => classifier.strip_prefix("natives-"),
        None => artifact.rsplit_once("-natives-").map(|(_, target)| target),
    }?;
    matches!(
        target.split('-').next()?,
        "windows" | "linux" | "macos" | "osx" | "freebsd" | "android"
    )
    .then_some(target)
}

fn windows_x64(target: &str) -> bool {
    matches!(
        target,
        "windows" | "windows-64" | "windows-x64" | "windows-x86_64" | "windows-amd64"
    )
}

/// Resolve the base artifact of a libraries[] entry.
///
/// Returns Ok(None) when a rule excludes the entry. The returned record always
/// carries native_key/extract_exclude even when has_base_download is false, so
/// callers can still resolve the native classifier.
pub fn resolve_library(
    item: &Value,
    environment: &RuleEnvironment,
    policy: &LibraryUrlPolicy,
) -> Result<Option<ResolvedLibrary>, PlanError> {
    if !is_allowed(item.get("rules"), environment) {
        return Ok(None);
    }
    let name = get_str(item, "name");
    // Some external formats only constrain the OS in their rules. An explicit
    // platform suffix further narrows that rule for the supported Win64 runtime.
    if environment.os_name == "windows"
        && matches!(environment.os_arch.as_str(), "x64" | "amd64" | "x86_64")
        && native_target(&name).is_some_and(|t| !windows_x64(t))
    {
        return Ok(None);
    }
    let downloads = item.get("downloads").filter(|value| value.is_object());
    let artifact = downloads
        .and_then(|value| value.get("artifact"))
        .filter(|value| value.is_object());
    let relative_path = artifact
        .and_then(|value| get_str_opt(value, "path"))
        .or_else(|| maven_path(&name))
        .unwrap_or_default();
    let legacy_url = get_str_opt(item, "url");
    let has_base_download = artifact.is_some() || legacy_url.is_some();
    let base_url = policy.base_for(&name, legacy_url.as_deref());
    let url = artifact
        .and_then(|value| get_str_opt(value, "url"))
        .or_else(|| {
            if relative_path.is_empty() || !has_base_download {
                None
            } else {
                Some(format!("{base_url}{relative_path}"))
            }
        });

    let mut native_key = None;
    let mut old_style_native = false;
    if let Some(natives) = item.get("natives").filter(|value| value.is_object()) {
        if let Some(value) = get_str_opt(natives, "windows") {
            native_key = Some(value.replace("${arch}", "64"));
            old_style_native = true;
        }
    }
    let name_native = !old_style_native
        && name.split(':').nth(3).is_some()
        && native_target(&name).is_some_and(windows_x64);
    if name_native {
        native_key = Some("natives-windows".to_string());
    }

    let sha1 = artifact
        .and_then(|value| get_str_opt(value, "sha1"))
        .or_else(|| get_str_opt(item, "sha1"));
    let size = artifact
        .and_then(|value| value.get("size"))
        .and_then(Value::as_u64)
        .or_else(|| item.get("size").and_then(Value::as_u64));
    let extract_exclude = extract_excludes(item);

    Ok(Some(ResolvedLibrary {
        name,
        relative_path,
        url,
        base_url,
        has_base_download,
        sha1,
        size,
        is_native: name_native,
        native_key,
        extract_exclude,
    }))
}

/// Resolve the Windows classifier archive of an old-style native library.
pub fn resolve_native_classifier(
    item: &Value,
    native_key: &str,
    policy: &LibraryUrlPolicy,
) -> Option<ResolvedLibrary> {
    let name = get_str(item, "name");
    let downloads = item.get("downloads").filter(|value| value.is_object())?;
    let classifiers = downloads
        .get("classifiers")
        .filter(|value| value.is_object())?;
    let compatible_alias = native_key.strip_prefix("natives-").is_some_and(windows_x64);
    let (selected_key, classifier) = std::iter::once(native_key)
        .chain(
            ["natives-windows", "natives-windows-64"]
                .into_iter()
                .filter(|_| compatible_alias),
        )
        .find_map(|key| classifiers.get(key).map(|entry| (key, entry)))?;
    let relative_path = get_str_opt(classifier, "path").or_else(|| {
        let parts: Vec<&str> = name.split(':').collect();
        if parts.len() >= 3 {
            Some(format!(
                "{}/{}/{}/{}-{}-{}.jar",
                parts[0].replace('.', "/"),
                parts[1],
                parts[2],
                parts[1],
                parts[2],
                selected_key
            ))
        } else {
            None
        }
    })?;
    let legacy_url = get_str_opt(item, "url");
    let base_url = policy.base_for(&name, legacy_url.as_deref());
    Some(ResolvedLibrary {
        name,
        relative_path,
        url: get_str_opt(classifier, "url"),
        base_url,
        has_base_download: true,
        sha1: get_str_opt(classifier, "sha1"),
        size: classifier.get("size").and_then(Value::as_u64),
        is_native: true,
        native_key: Some(selected_key.to_string()),
        extract_exclude: extract_excludes(item),
    })
}

fn extract_excludes(item: &Value) -> Vec<String> {
    item.get("extract")
        .and_then(|value| value.get("exclude"))
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Turn a Maven coordinate into its repository-relative path.
pub fn maven_path(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let mut extension = "jar".to_string();
    let mut name = name;
    if let Some(at) = name.find('@') {
        extension = name[at + 1..].to_string();
        name = &name[..at];
    }
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).copied().unwrap_or("");
    let file = if classifier.is_empty() {
        format!("{artifact}-{version}.{extension}")
    } else {
        format!("{artifact}-{version}-{classifier}.{extension}")
    };
    Some(format!("{group}/{artifact}/{version}/{file}"))
}

pub(crate) fn has_split_native_layout(jvm_arguments: &[Value]) -> bool {
    for arg in jvm_arguments {
        if let Some(text) = arg.as_str() {
            if text.contains("${natives_directory}/java") {
                return true;
            }
        }
        if arg.is_object() {
            if let Some(value) = arg.get("value") {
                if let Some(text) = value.as_str() {
                    if text.contains("${natives_directory}/java") {
                        return true;
                    }
                } else if let Some(array) = value.as_array() {
                    for item in array {
                        if item
                            .as_str()
                            .map(|s| s.contains("${natives_directory}/java"))
                            .unwrap_or(false)
                        {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Fields that decide whether two libraries replace each other during
/// inheritance merging. Implemented by the install and launch views so the
/// merge rule itself exists once.
pub(crate) trait MergeableLibrary {
    fn merge_name(&self) -> &str;
    fn merge_relative_path(&self) -> &str;
    fn merge_is_native(&self) -> bool;
    fn merge_native_key(&self) -> Option<&str>;
}

pub(crate) fn merge_libraries<T: MergeableLibrary + Clone>(parent: &[T], child: &[T]) -> Vec<T> {
    let mut merged: Vec<T> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for library in parent.iter().chain(child.iter()) {
        let key = library_merge_key(library).to_lowercase();
        if let Some(position) = index.get(&key) {
            merged[*position] = library.clone();
        } else {
            index.insert(key, merged.len());
            merged.push(library.clone());
        }
    }
    merged
}

fn library_merge_key(library: &impl MergeableLibrary) -> String {
    let mut name = if library.merge_name().is_empty() {
        library.merge_relative_path().to_string()
    } else {
        library.merge_name().to_string()
    };
    let mut extension = String::new();
    if let Some(at) = name.find('@') {
        extension = name[at..].to_string();
        name.truncate(at);
    }
    let parts: Vec<&str> = name.split(':').collect();
    let group = parts.first().copied().unwrap_or("");
    let artifact = parts.get(1).copied().unwrap_or(name.as_str());
    let mut classifier = parts.get(3).copied().unwrap_or("");
    if library.merge_is_native() && classifier.is_empty() {
        classifier = library.merge_native_key().unwrap_or("native");
    }
    format!(
        "{}:{}:{}{}{}",
        group,
        artifact,
        classifier,
        extension,
        if library.merge_is_native() {
            "|native"
        } else {
            "|jar"
        }
    )
}

/// The facts the classpath rule needs from a library row, whichever side
/// parsed it.
pub(crate) trait ClasspathEntry {
    fn classpath_name(&self) -> &str;
    fn classpath_relative(&self) -> &str;
    fn classpath_is_native(&self) -> bool;
}

/// The one classpath rule for both install planning and launching.
///
/// Legacy extract-only classifiers stay off the classpath. A relative path that could escape the libraries
/// directory is an error rather than a silently joined path. Callers that are
/// about to spawn the game may pass an existence predicate; planning passes
/// None so it stays pure.
pub(crate) fn build_classpath<'a, T, I>(
    libraries: I,
    libraries_dir: &Path,
    jvm_arguments: &[Value],
    client_jar: &Path,
    exists: Option<&dyn Fn(&Path) -> bool>,
) -> Result<Vec<PathBuf>, PlanError>
where
    T: ClasspathEntry + 'a,
    I: IntoIterator<Item = &'a T>,
{
    let split_native_layout = has_split_native_layout(jvm_arguments);
    let mut seen: HashSet<String> = HashSet::new();
    let mut classpath: Vec<PathBuf> = Vec::new();
    for library in libraries {
        let relative = library.classpath_relative();
        if relative.is_empty() {
            continue;
        }
        let name = library.classpath_name();
        let include = match native_target(name) {
            // Standalone platform artifacts are ordinary classpath JARs. A native
            // explicitly selected for extraction stays extract-only unless the
            // profile declares the split (classpath + extraction) arrangement.
            Some(target) => {
                windows_x64(target) && (!library.classpath_is_native() || split_native_layout)
            }
            None => !library.classpath_is_native(),
        };
        if !include {
            continue;
        }
        let path = SafeRelativePath::parse(relative)?.join_to(libraries_dir);
        if let Some(exists) = exists {
            if !exists(&path) {
                continue;
            }
        }
        if seen.insert(path.to_string_lossy().to_lowercase()) {
            classpath.push(path);
        }
    }
    if seen.insert(client_jar.to_string_lossy().to_lowercase()) {
        classpath.push(client_jar.to_path_buf());
    }
    Ok(classpath)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fallback_classifier_without_path_uses_its_actual_key_and_never_crosses_bitness() {
        let item =
            json!({"name":"fixture:input:1","downloads":{"classifiers":{"natives-windows":{}}}});
        let policy = LibraryUrlPolicy::default();
        let selected = resolve_native_classifier(&item, "natives-windows-64", &policy).unwrap();
        assert_eq!(
            selected.relative_path,
            "fixture/input/1/input-1-natives-windows.jar"
        );
        assert_eq!(selected.native_key.as_deref(), Some("natives-windows"));
        assert!(resolve_native_classifier(&item, "natives-windows-arm64", &policy).is_none());
        let x86 =
            json!({"name":"fixture:input:1","downloads":{"classifiers":{"natives-windows-32":{}}}});
        assert!(resolve_native_classifier(&x86, "natives-windows-64", &policy).is_none());
    }
    #[test]
    fn classifier_only_native_library_has_no_base_download() {
        let item = json!({
            "name": "net.java.jinput:jinput-platform:2.0.5",
            "downloads": {
                "classifiers": {
                    "natives-windows": {
                        "path": "net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-windows.jar",
                        "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                        "size": 4,
                        "url": "https://example.test/jinput-platform-natives-windows.jar"
                    }
                }
            },
            "natives": { "windows": "natives-windows" }
        });
        let policy = LibraryUrlPolicy::default();
        let resolved = resolve_library(&item, &RuleEnvironment::default(), &policy)
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved.relative_path,
            "net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5.jar"
        );
        assert!(!resolved.has_base_download);
        assert_eq!(resolved.url, None);
        assert_eq!(resolved.native_key.as_deref(), Some("natives-windows"));
        let native = resolve_native_classifier(&item, "natives-windows", &policy).unwrap();
        assert!(native.is_native);
        assert!(native
            .relative_path
            .ends_with("jinput-platform-2.0.5-natives-windows.jar"));
    }

    #[test]
    fn artifact_keeps_its_own_url_and_base() {
        let item = json!({
            "name": "com.example:demo:1.0",
            "url": "https://mirror.example.test/",
            "downloads": {
                "artifact": {
                    "path": "com/example/demo/1.0/demo-1.0.jar",
                    "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size": 7,
                    "url": "https://cdn.example.test/demo.jar"
                }
            }
        });
        let resolved = resolve_library(
            &item,
            &RuleEnvironment::default(),
            &LibraryUrlPolicy::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            resolved.url.as_deref(),
            Some("https://cdn.example.test/demo.jar")
        );
        assert_eq!(resolved.base_url, "https://mirror.example.test/");
        assert!(resolved.has_base_download);
    }

    #[test]
    fn name_prefix_policy_selects_a_mirror() {
        let item = json!({
            "name": "com.example:demo:1.0",
            "downloads": {
                "artifact": {
                    "path": "com/example/demo/1.0/demo-1.0.jar",
                    "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size": 7
                }
            }
        });
        let policy = LibraryUrlPolicy {
            default_base_url: "https://default.test/".to_string(),
            url_for_name_prefix: vec![(
                "com.example".to_string(),
                "https://mirror.example.test/repo".to_string(),
            )],
        };
        let resolved = resolve_library(&item, &RuleEnvironment::default(), &policy)
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved.url.as_deref(),
            Some("https://mirror.example.test/repo/com/example/demo/1.0/demo-1.0.jar")
        );
        assert_eq!(resolved.base_url, "https://mirror.example.test/repo/");
    }

    #[test]
    fn name_prefix_respects_group_boundaries() {
        assert!(group_prefix_matches("com.example:demo:1.0", "com.example"));
        assert!(group_prefix_matches("com.example", "com.example"));
        assert!(group_prefix_matches(
            "com.example.sub:demo:1.0",
            "com.example"
        ));
        assert!(!group_prefix_matches("com.examples:foo:1.0", "com.example"));
        assert!(!group_prefix_matches("org.example:demo:1.0", "com.example"));
    }

    #[test]
    fn unmatched_name_uses_the_default_base() {
        let item = json!({
            "name": "org.other:demo:1.0",
            "downloads": {
                "artifact": {
                    "path": "org/other/demo/1.0/demo-1.0.jar",
                    "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size": 7
                }
            }
        });
        let policy = LibraryUrlPolicy {
            default_base_url: "https://default.test/".to_string(),
            url_for_name_prefix: vec![(
                "com.example".to_string(),
                "https://mirror.example.test/repo".to_string(),
            )],
        };
        let resolved = resolve_library(&item, &RuleEnvironment::default(), &policy)
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved.url.as_deref(),
            Some("https://default.test/org/other/demo/1.0/demo-1.0.jar")
        );
        assert_eq!(resolved.base_url, "https://default.test/");
    }
}
