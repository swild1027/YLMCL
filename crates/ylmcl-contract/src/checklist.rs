use crate::ModMetadataSource;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayChecklist {
    pub format: u16,
    pub game: Option<String>,
    pub declared_vanilla: bool,
    pub unknown_components: u32,
    /// Only versioned components declared in this instance record.
    pub loaders: std::collections::BTreeMap<String, String>,
    pub mods: Vec<ChecklistMod>,
    /// Files with readable contents but no trustworthy descriptor identity (v2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fingerprint_only: Vec<ChecklistFile>,
    /// v2: unreadable contents or unresolved directory/listing issues.
    /// v1 also counted omitted files with unrecognised identities.
    pub unknown_files: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChecklistFile {
    pub sha1: String,
    pub file_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChecklistMod {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    pub id: String,
    pub version: Option<String>,
    pub sha1: Option<String>,
    pub source: ModMetadataSource,
    pub client_only: bool,
    /// Secondary identities belong to their enclosing archive; its version/hash is not theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provided_ids: Option<Vec<String>>,
}

#[derive(Debug, Default, Serialize)]
pub struct ChecklistComparison {
    pub differences: Vec<String>,
    pub client_only: Vec<String>,
    pub unknown: Vec<String>,
    pub matching_mods: u32,
    pub matching_files: u32,
}

/// Portable, read-only extension snapshot comparison. No submitted path is used for I/O.
pub fn compare_extension_snapshots(
    base: &serde_json::Value,
    local: &serde_json::Value,
    candidate: &serde_json::Value,
) -> Result<Vec<ylmcl_core::environment::FileDifference>, crate::CommandError> {
    use ylmcl_core::environment::EnvironmentSnapshot;
    fn parse(v: &serde_json::Value) -> Result<EnvironmentSnapshot, crate::CommandError> {
        let raw = serde_json::to_vec(v)
            .map_err(|e| crate::CommandError::invalid_argument(e.to_string()))?;
        if raw.len() > 2 * 1024 * 1024 {
            return Err(crate::CommandError::invalid_argument("扩展清单超过 2 MiB"));
        }
        let mut env: EnvironmentSnapshot = serde_json::from_slice(&raw)
            .map_err(|e| crate::CommandError::invalid_argument(e.to_string()))?;
        if env.files.len() > 10000
            || env.files.iter().any(|(p, h)| {
                !p.split_once('/').is_some_and(|(d, n)| {
                    matches!(d, "mods" | "plugins")
                        && !n.contains(['/', '\\'])
                        && ylmcl_core::SafeRelativePath::parse(p).is_ok()
                }) || h
                    .as_ref()
                    .is_some_and(|s| s.len() != 40 || !s.bytes().all(|c| c.is_ascii_hexdigit()))
            })
        {
            return Err(crate::CommandError::invalid_argument("清单含无效文件记录"));
        }
        for hash in env.files.values_mut().flatten() {
            hash.make_ascii_lowercase();
        }
        Ok(env)
    }
    Ok(EnvironmentSnapshot::differences(
        &parse(base)?,
        &parse(local)?,
        &parse(candidate)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::compare_extension_snapshots;
    use serde_json::json;

    #[test]
    fn extension_snapshot_comparison_treats_hex_case_as_the_same_digest() {
        let local = json!({"components":[],"files":{"mods/mod.jar":"ab".repeat(20)}});
        let pasted = json!({"components":[],"files":{"mods/mod.jar":"AB".repeat(20)}});
        assert!(compare_extension_snapshots(&pasted, &local, &pasted)
            .unwrap()
            .is_empty());
    }
}
