//! The small head and the immutable material manifest are staged in the game-root transaction.
use crate::{sha1_hex, StorageError};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionHead {
    pub instance: String,
    pub publication: String,
    pub previous: Option<String>,
    pub registry_baseline: Option<String>,
    pub number: u64,
    pub marker: PathBuf,
    pub isolated: bool,
    pub written: usize,
    pub reused: usize,
    pub network_bytes: u64,
    pub unix_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Material {
    pub sha1: String,
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Revision {
    pub head: RevisionHead,
    pub documents: Vec<(String, String)>,
    pub materials: BTreeMap<String, Material>,
}

pub fn head_path(instance: &str) -> PathBuf {
    PathBuf::from(".ylmcl/revisions")
        .join(sha1_hex(instance.as_bytes()))
        .join("current.json")
}
pub fn manifest_path(instance: &str, publication: &str) -> Result<PathBuf, StorageError> {
    let dir = head_path(instance);
    if publication.len() > 80
        || publication.is_empty()
        || !publication.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return Err(StorageError::InvalidPath {
            path: dir,
            reason: "invalid publication id",
        });
    }
    Ok(dir.with_file_name(format!("{publication}.json")))
}
pub fn read_head(root: &Path, instance: &str) -> Result<Option<RevisionHead>, StorageError> {
    read_head_with_digest(root, instance).map(|record| record.map(|(head, _)| head))
}
pub fn read_head_with_digest(
    root: &Path,
    instance: &str,
) -> Result<Option<(RevisionHead, String)>, StorageError> {
    let path = root.join(head_path(instance));
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(StorageError::Io {
                op: "read_revision",
                path,
                source,
            })
        }
    };
    let head: RevisionHead =
        serde_json::from_slice(&bytes).map_err(|source| StorageError::Json {
            path: path.clone(),
            source,
        })?;
    manifest_path(instance, &head.publication)?;
    if head.instance != instance
        || head.number == 0
        || !head.marker.starts_with("versions")
        || head
            .marker
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(StorageError::InvalidPath {
            path,
            reason: "revision does not identify this instance and marker",
        });
    }
    Ok(Some((head, sha1_hex(&bytes))))
}
