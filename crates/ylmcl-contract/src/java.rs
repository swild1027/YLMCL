//! Java facts and acquisition requests shared by every transport.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaRuntime {
    pub path: PathBuf,
    pub source: String,
    pub version: Option<String>,
    pub major: Option<i32>,
    pub architecture: Option<String>,
    pub vendor: Option<String>,
    pub early_access: bool,
    pub available: bool,
    pub diagnostic: Option<String>,
    pub managed_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaInventory {
    pub runtimes: Vec<JavaRuntime>,
    pub failures: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaDeletePreview {
    #[serde(default)]
    pub confirmation: String,
    pub path: PathBuf,
    pub root: PathBuf,
    pub version: Option<String>,
    pub instances: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceJavaStatus {
    #[serde(default)]
    pub selection: crate::JavaSelection,
    #[serde(default)]
    pub policy_issue: Option<String>,
    pub instance_id: String,
    pub recommended_major: Option<i32>,
    pub compatible_majors: Vec<i32>,
    pub configured_path: Option<PathBuf>,
    pub runtime: Option<JavaRuntime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JavaImageType {
    Jre,
    Jdk,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaRelease {
    pub id: String,
    pub major: i32,
    pub version: String,
    pub image_type: JavaImageType,
    pub architecture: String,
    pub os: String,
    pub release_channel: String,
    pub published_at: Option<String>,
    pub size: u64,
    pub sha256: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaCatalogRequest {
    pub major: i32,
    pub image_type: JavaImageType,
    #[serde(default)]
    pub early_access: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaInstallRequest {
    /// Fixed, verified artifact metadata survives task retries and catalog rotation.
    pub release: JavaRelease,
}
