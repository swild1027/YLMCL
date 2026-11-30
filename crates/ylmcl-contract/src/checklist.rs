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
    pub unknown_files: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChecklistMod {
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
}
