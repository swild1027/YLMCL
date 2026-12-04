use serde::{Deserialize, Serialize};

use crate::ResourceSource;

#[derive(Debug, Serialize, Deserialize)]
pub struct ServerPackChoice {
    pub source: ResourceSource,
    pub project_id: String,
    pub file_id: String,
    pub game_version: String,
}

/// Source-resolved artifact sent from AppService to the optional manager.
/// The provider credential stays in AppService.
#[derive(Debug, Serialize, Deserialize)]
pub struct ServerPackDownload {
    pub source: ResourceSource,
    pub name: String,
    pub version: String,
    pub url: String,
    pub sha1: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<ServerPackCompanion>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ServerPackCompanion {
    pub url: String,
    pub sha1: String,
    pub size: u64,
}

fn is_modrinth(source: &ResourceSource) -> bool {
    *source == ResourceSource::Modrinth
}

/// Pins the artifact displayed by the server catalog. The caller never supplies a URL.
#[derive(Debug, Serialize, Deserialize)]
pub struct ServerExtensionChoice {
    // Legacy Modrinth receipts are keyed by their serialized bytes.
    #[serde(default, skip_serializing_if = "is_modrinth")]
    pub source: ResourceSource,
    pub project_id: String,
    pub file_id: String,
    pub game_version: String,
    pub loader: String,
    pub sha1: String,
    pub file_name: String,
}
