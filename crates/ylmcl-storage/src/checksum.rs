const COPY_BUFFER: usize = 64 * 1024;

use std::path::Path;

use sha1::{Digest, Sha1};
use tokio::io::AsyncReadExt;

use crate::error::StorageError;

/// A SHA-1 value and the optional exact size expected for the same artifact.
///
/// SHA-1 is used here because it is what the Minecraft ecosystem publishes.
/// It is an integrity check, not a cryptographic authenticity guarantee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedSha1 {
    hex: String,
    digest: [u8; 20],
    size: Option<u64>,
}

impl ExpectedSha1 {
    pub fn new(hex_value: impl Into<String>, size: Option<u64>) -> Result<Self, StorageError> {
        let raw = hex_value.into();
        let normalized = raw.trim().to_ascii_lowercase();
        let bytes = hex::decode(&normalized)
            .map_err(|_| StorageError::InvalidChecksum { value: raw.clone() })?;
        if bytes.len() != 20 {
            return Err(StorageError::InvalidChecksum { value: raw });
        }
        let mut digest = [0_u8; 20];
        digest.copy_from_slice(&bytes);
        Ok(Self {
            hex: normalized,
            digest,
            size,
        })
    }

    pub fn of_bytes(bytes: &[u8]) -> Self {
        let digest = Sha1::digest(bytes);
        let mut value = [0_u8; 20];
        value.copy_from_slice(&digest);
        Self {
            hex: hex::encode(digest),
            digest: value,
            size: Some(bytes.len() as u64),
        }
    }

    pub fn hex(&self) -> &str {
        &self.hex
    }

    pub fn digest(&self) -> [u8; 20] {
        self.digest
    }

    pub fn size(&self) -> Option<u64> {
        self.size
    }
}

/// Whether an atomic write must be verified before it becomes visible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Integrity {
    Sha1(ExpectedSha1),
    /// The caller owns integrity checks, for local documents or immutable bytes
    /// already checked against a source digest. Install staging requires Sha1.
    None,
}

impl Integrity {
    pub fn sha1(hex_value: impl Into<String>, size: Option<u64>) -> Result<Self, StorageError> {
        Ok(Self::Sha1(ExpectedSha1::new(hex_value, size)?))
    }

    pub fn expected_sha1(&self) -> Option<&ExpectedSha1> {
        match self {
            Self::Sha1(value) => Some(value),
            Self::None => None,
        }
    }

    pub fn expected_size(&self) -> Option<u64> {
        self.expected_sha1().and_then(ExpectedSha1::size)
    }
}

pub fn sha1_digest(bytes: &[u8]) -> [u8; 20] {
    let digest = Sha1::digest(bytes);
    let mut value = [0_u8; 20];
    value.copy_from_slice(&digest);
    value
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(sha1_digest(bytes))
}

/// Streaming counterpart for synchronous managed-file operations.
pub fn sha1_file_blocking(path: &Path) -> Result<String, StorageError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|source| StorageError::Io {
        op: "open_for_hash",
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = Sha1::new();
    let mut buffer = [0_u8; COPY_BUFFER];
    loop {
        let read = file.read(&mut buffer).map_err(|source| StorageError::Io {
            op: "read_for_hash",
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Hash a file without loading it into memory, for cache and target checks.
pub async fn sha1_file(path: &Path) -> Result<String, StorageError> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|source| StorageError::Io {
            op: "open_for_hash",
            path: path.to_path_buf(),
            source,
        })?;
    let mut hasher = Sha1::new();
    let mut buffer = vec![0_u8; COPY_BUFFER];
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(|source| StorageError::Io {
                op: "read_for_hash",
                path: path.to_path_buf(),
                source,
            })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}
