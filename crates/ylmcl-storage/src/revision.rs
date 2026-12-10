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
    validate(&head, instance, &path)?;
    Ok(Some((head, sha1_hex(&bytes))))
}

fn validate(head: &RevisionHead, instance: &str, path: &Path) -> Result<(), StorageError> {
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
            path: path.to_owned(),
            reason: "revision does not identify this instance and marker",
        });
    }
    Ok(())
}

/// Called for an abandoned attempt, not on every history read. An immutable
/// publication survives journal cleanup and later installations. While the
/// journal exists, a visible revision file by itself is NOT a commit decision.
pub fn confirms_publication(
    root: &Path,
    owner: &str,
    expected: &RevisionHead,
) -> Result<bool, StorageError> {
    let path = root.join(manifest_path(owner, &expected.publication)?);
    validate(expected, owner, &path)?;
    use crate::install::{CommitState, TransactionEvidence};
    let decision = crate::install::transaction_evidence(
        &crate::install::state_dir_for(root),
        &expected.publication,
    )?;
    if matches!(
        decision,
        TransactionEvidence::Decision(CommitState::Uncommitted)
    ) {
        return Ok(false);
    }
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && !matches!(
                    decision,
                    TransactionEvidence::Decision(CommitState::Committed)
                ) =>
        {
            return Ok(false)
        }
        Err(source) => {
            return Err(StorageError::Io {
                op: "read_attempt_publication",
                path,
                source,
            })
        }
    };
    if matches!(decision, TransactionEvidence::NoManifest) {
        // A visible revision with a leftover directory but no journal could
        // be an interrupted cleanup. Neither replay nor guess success.
        return Err(StorageError::InvalidPath {
            path,
            reason: "published revision has an unsettled transaction with no decision",
        });
    }
    #[derive(Deserialize)]
    struct Evidence {
        head: RevisionHead,
    }
    let evidence: Evidence =
        serde_json::from_reader(std::io::BufReader::new(file)).map_err(|source| {
            StorageError::Json {
                path: path.clone(),
                source,
            }
        })?;
    if &evidence.head != expected {
        return Err(StorageError::InvalidPath {
            path,
            reason: "publication does not match the task checkpoint",
        });
    }
    Ok(true)
}

/// Read just the last committed material manifest, with a fixed discovery
/// budget. A pending head does not advertise its outputs as donor hints.
pub fn current_materials(
    root: &Path,
    owner: &str,
) -> Result<Option<BTreeMap<String, Material>>, StorageError> {
    use std::io::Read;
    let Some(head) = read_head(root, owner)? else {
        return Ok(None);
    };
    if matches!(
        crate::install::transaction_commit_state(
            &crate::install::state_dir_for(root),
            &head.publication
        )?,
        Some(crate::install::CommitState::Uncommitted)
    ) {
        return Ok(None);
    }
    let path = root.join(manifest_path(owner, &head.publication)?);
    let file = std::fs::File::open(&path).map_err(|source| StorageError::Io {
        op: "open_material_manifest",
        path: path.clone(),
        source,
    })?;
    const MAX: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    file.take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| StorageError::Io {
            op: "read_material_manifest",
            path: path.clone(),
            source,
        })?;
    if bytes.len() as u64 > MAX {
        return Ok(None);
    }
    let data: Revision =
        serde_json::from_slice(&bytes).map_err(|source| StorageError::Json { path, source })?;
    Ok((data.head == head).then_some(data.materials))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_newer_head_or_another_instances_marker_cannot_prove_this_attempt() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let older = RevisionHead {
            instance: "owner".into(),
            publication: "1-1".into(),
            number: 1,
            previous: None,
            registry_baseline: None,
            marker: "versions/game/game.json".into(),
            isolated: false,
            written: 1,
            reused: 0,
            network_bytes: 9,
            unix_ms: 10,
        };
        let newer = RevisionHead {
            publication: "1-2".into(),
            number: 2,
            previous: Some(older.publication.clone()),
            ..older.clone()
        };
        let head = root.join(head_path("owner"));
        std::fs::create_dir_all(head.parent().unwrap()).unwrap();
        std::fs::write(head, serde_json::to_vec(&newer).unwrap()).unwrap();
        assert!(!confirms_publication(root, "owner", &older).unwrap());
        let manifest = root.join(manifest_path("owner", "1-1").unwrap());
        std::fs::write(
            &manifest,
            serde_json::to_vec(&Revision {
                head: older.clone(),
                documents: vec![],
                materials: BTreeMap::new(),
            })
            .unwrap(),
        )
        .unwrap();
        assert!(confirms_publication(root, "owner", &older).unwrap());
        let undecided = crate::install::state_dir_for(root)
            .join(format!("{}1-1", crate::install::TRANSACTION_PREFIX));
        std::fs::create_dir(&undecided).unwrap();
        assert!(
            confirms_publication(root, "owner", &older).is_err(),
            "visible revision without a decision cannot authorize replay"
        );
        std::fs::remove_dir(undecided).unwrap();
        assert!(confirms_publication(root, "another", &older).is_err());
        let mismatch = RevisionHead {
            number: 99,
            ..older
        };
        assert!(confirms_publication(root, "owner", &mismatch).is_err());
        std::fs::write(&manifest, b"{").unwrap();
        assert!(confirms_publication(root, "owner", &mismatch).is_err());
    }
}
