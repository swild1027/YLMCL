//! Source-declared file hashes. Minecraft still uses SHA-1; pack formats also
//! publish SHA-2, MD5 and CurseForge's whitespace-normalized Murmur2.
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::LazyLock;

use md5_simd::Md5;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use tokio::sync::{oneshot, Semaphore};

use crate::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
    Sha512,
    Md5,
    Murmur2,
}

impl HashAlgorithm {
    pub fn parse(value: &str) -> Result<Self, StorageError> {
        match value {
            "sha1" => Ok(Self::Sha1),
            "sha256" => Ok(Self::Sha256),
            "sha512" => Ok(Self::Sha512),
            "md5" => Ok(Self::Md5),
            "murmur2" => Ok(Self::Murmur2),
            _ => Err(StorageError::InvalidChecksum {
                value: format!("unsupported hash format {value}"),
            }),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Sha1 => "sha1",
            Self::Sha256 => "sha256",
            Self::Sha512 => "sha512",
            Self::Md5 => "md5",
            Self::Murmur2 => "murmur2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FileHash {
    pub algorithm: HashAlgorithm,
    pub value: String,
}

impl FileHash {
    pub fn can_identify_installed_material(&self) -> bool {
        matches!(
            self.algorithm,
            HashAlgorithm::Sha1 | HashAlgorithm::Sha256 | HashAlgorithm::Sha512
        )
    }
    pub fn sha1(value: impl Into<String>) -> Self {
        Self {
            algorithm: HashAlgorithm::Sha1,
            value: value.into(),
        }
    }

    pub fn new(format: &str, value: impl Into<String>) -> Result<Self, StorageError> {
        Self {
            algorithm: HashAlgorithm::parse(format)?,
            value: value.into(),
        }
        .normalized()
    }

    pub fn normalized(&self) -> Result<Self, StorageError> {
        let value = self.value.trim().to_ascii_lowercase();
        let length = match self.algorithm {
            HashAlgorithm::Sha1 => 40,
            HashAlgorithm::Sha256 => 64,
            HashAlgorithm::Sha512 => 128,
            HashAlgorithm::Md5 => 32,
            HashAlgorithm::Murmur2 => 0,
        };
        let valid = if self.algorithm == HashAlgorithm::Murmur2 {
            value.parse::<u32>().is_ok()
        } else {
            value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        };
        if !valid {
            return Err(StorageError::InvalidChecksum {
                value: format!("{}:{}", self.algorithm.name(), self.value),
            });
        }
        let value = if self.algorithm == HashAlgorithm::Murmur2 {
            value.parse::<u32>().expect("validated number").to_string()
        } else {
            value
        };
        Ok(Self {
            algorithm: self.algorithm,
            value,
        })
    }
}

pub struct FileHashes {
    pub value: String,
    pub sha1: String,
}

struct ReadHashes {
    value: String,
    /// Only distinct from `value` when the requested algorithm is not SHA-1.
    alternate_sha1: Option<String>,
    size: u64,
}

enum Hasher {
    Sha1(Sha1),
    Sha256(Sha256),
    Sha512(Sha512),
    Md5(Md5),
    Murmur2(Murmur2),
}
impl Hasher {
    fn new(algorithm: HashAlgorithm, normalized_len: u64) -> Self {
        match algorithm {
            HashAlgorithm::Sha1 => Self::Sha1(Sha1::new()),
            HashAlgorithm::Sha256 => Self::Sha256(Sha256::new()),
            HashAlgorithm::Sha512 => Self::Sha512(Sha512::new()),
            HashAlgorithm::Md5 => Self::Md5(Md5::new()),
            HashAlgorithm::Murmur2 => Self::Murmur2(Murmur2::new(normalized_len)),
        }
    }
    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha1(h) => h.update(bytes),
            Self::Sha256(h) => h.update(bytes),
            Self::Sha512(h) => h.update(bytes),
            Self::Md5(h) => h.update(bytes),
            Self::Murmur2(h) => h.update(bytes),
        }
    }
    fn finish(self) -> String {
        match self {
            Self::Sha1(h) => hex::encode(h.finalize()),
            Self::Sha256(h) => hex::encode(h.finalize()),
            Self::Sha512(h) => hex::encode(h.finalize()),
            Self::Md5(h) => hex::encode(h.finalize()),
            Self::Murmur2(h) => h.finish().to_string(),
        }
    }
}
fn significant(byte: u8) -> bool {
    !matches!(byte, 9 | 10 | 13 | 32)
}

pub fn hash_bytes(bytes: &[u8], algorithm: HashAlgorithm) -> String {
    let normalized_len = if algorithm == HashAlgorithm::Murmur2 {
        bytes.iter().filter(|byte| significant(**byte)).count() as u64
    } else {
        0
    };
    let mut hasher = Hasher::new(algorithm, normalized_len);
    hasher.update(bytes);
    hasher.finish()
}

/// Independent small-file messages, preserving input order. The engine selects SIMD
/// only for compatible message lengths and CPUs.
pub fn md5_batch(inputs: &[&[u8]], outputs: &mut [[u8; 16]]) {
    md5_simd::Md5Engine::new().hash_many(inputs, outputs);
}

/// SHA-1 for cache/report identity and the source-declared hash share one pass.
/// Murmur2 alone needs a length pass because its seed includes filtered length.
pub async fn hash_file(path: &Path, algorithm: HashAlgorithm) -> Result<FileHashes, StorageError> {
    let ReadHashes {
        value,
        alternate_sha1,
        ..
    } = hash_on_worker(path, algorithm).await?;
    let sha1 = alternate_sha1.unwrap_or_else(|| value.clone());
    Ok(FileHashes { value, sha1 })
}

/// The length counts the bytes actually hashed, not a separate path stat.
pub(crate) async fn sha1_file_and_size(path: &Path) -> Result<(String, u64), StorageError> {
    let hashes = hash_on_worker(path, HashAlgorithm::Sha1).await?;
    Ok((hashes.value, hashes.size))
}

pub(crate) fn sha1_on_disk(path: &Path) -> Result<String, StorageError> {
    read_hashes(path, HashAlgorithm::Sha1, || false).map(|hashes| hashes.value)
}

async fn hash_on_worker(path: &Path, algorithm: HashAlgorithm) -> Result<ReadHashes, StorageError> {
    // One blocking job owns the file and buffer from open through verification.
    // Cap simultaneous disk reads across download managers and cache consumers.
    static READERS: LazyLock<Semaphore> = LazyLock::new(|| {
        Semaphore::new(
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8),
        )
    });
    let reader = READERS
        .acquire()
        .await
        .expect("hash reader gate remains open");
    let (reply, result) = oneshot::channel();
    let file_path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let _reader = reader;
        if reply.is_closed() {
            return;
        }
        let hashes = read_hashes(&file_path, algorithm, || reply.is_closed());
        let _ = reply.send(hashes);
    });
    result.await.map_err(|error| StorageError::Io {
        op: "hash_file",
        path: path.to_owned(),
        source: std::io::Error::other(error),
    })?
}

/// Hash the exact object this caller already observed, keeping its handle and
/// restoring the file cursor for a possible rollback copy.
pub(crate) async fn sha1_opened(
    path: &Path,
    mut file: std::fs::File,
) -> Result<(std::fs::File, String), StorageError> {
    let path = path.to_owned();
    let diagnostic = path.clone();
    tokio::task::spawn_blocking(move || {
        let hashes = read_hashes_from(&mut file, &path, HashAlgorithm::Sha1, || false)?;
        file.rewind().map_err(|source| StorageError::Io {
            op: "rewind_file",
            path,
            source,
        })?;
        Ok((file, hashes.value))
    })
    .await
    .map_err(|source| StorageError::Io {
        op: "hash_opened_file",
        path: diagnostic,
        source: std::io::Error::other(source),
    })?
}

fn read_hashes(
    path: &Path,
    algorithm: HashAlgorithm,
    cancelled: impl Fn() -> bool,
) -> Result<ReadHashes, StorageError> {
    let mut file = std::fs::File::open(path).map_err(|source| StorageError::Io {
        op: "open_hash_file",
        path: path.to_owned(),
        source,
    })?;
    read_hashes_from(&mut file, path, algorithm, cancelled)
}

fn read_hashes_from(
    file: &mut std::fs::File,
    path: &Path,
    algorithm: HashAlgorithm,
    cancelled: impl Fn() -> bool,
) -> Result<ReadHashes, StorageError> {
    let io_error = |source| StorageError::Io {
        op: "hash_file",
        path: path.to_path_buf(),
        source,
    };
    let mut buffer = [0u8; 64 * 1024];
    let read_block = |file: &mut std::fs::File, buffer: &mut [u8]| {
        if cancelled() {
            return Err(StorageError::Cancelled {
                target: path.to_owned(),
            });
        }
        loop {
            match file.read(buffer) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                result => return result.map_err(io_error),
            }
        }
    };
    let mut length = 0;
    if algorithm == HashAlgorithm::Murmur2 {
        loop {
            let read = read_block(file, &mut buffer)?;
            if read == 0 {
                break;
            }
            length += buffer[..read]
                .iter()
                .filter(|byte| significant(**byte))
                .count() as u64;
        }
        file.rewind().map_err(io_error)?;
    }
    let mut hasher = Hasher::new(algorithm, length);
    let mut sha1 = (algorithm != HashAlgorithm::Sha1).then(Sha1::new);
    let mut size = 0;
    loop {
        let read = read_block(file, &mut buffer)?;
        if read == 0 {
            break;
        }
        size += read as u64;
        hasher.update(&buffer[..read]);
        if let Some(sha1) = &mut sha1 {
            sha1.update(&buffer[..read]);
        }
    }
    Ok(ReadHashes {
        value: hasher.finish(),
        alternate_sha1: sha1.map(|sha1| hex::encode(sha1.finalize())),
        size,
    })
}

struct Murmur2 {
    hash: u32,
    word: u32,
    used: u32,
}
impl Murmur2 {
    fn new(length: u64) -> Self {
        Self {
            hash: 1 ^ (length as u32),
            word: 0,
            used: 0,
        }
    }
    fn update(&mut self, bytes: &[u8]) {
        const M: u32 = 0x5bd1e995;
        for byte in bytes.iter().copied().filter(|byte| significant(*byte)) {
            self.word |= (byte as u32) << (self.used * 8);
            self.used += 1;
            if self.used == 4 {
                let mut k = self.word.wrapping_mul(M);
                k ^= k >> 24;
                k = k.wrapping_mul(M);
                self.hash = self.hash.wrapping_mul(M) ^ k;
                self.word = 0;
                self.used = 0;
            }
        }
    }
    fn finish(mut self) -> u32 {
        if self.used > 0 {
            self.hash ^= self.word;
            self.hash = self.hash.wrapping_mul(0x5bd1e995);
        }
        self.hash ^= self.hash >> 13;
        self.hash = self.hash.wrapping_mul(0x5bd1e995);
        self.hash ^= self.hash >> 15;
        self.hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abandoned_hash_stops_between_blocks_including_the_murmur_length_pass() {
        use std::cell::Cell;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("multiple-blocks");
        std::fs::write(&path, vec![b'a'; 256 * 1024]).unwrap();
        for algorithm in [HashAlgorithm::Sha1, HashAlgorithm::Murmur2] {
            let polls = Cell::new(0);
            let result = read_hashes(&path, algorithm, || {
                polls.set(polls.get() + 1);
                polls.get() == 2
            });
            assert!(matches!(result, Err(StorageError::Cancelled { target }) if target == path));
            assert_eq!(polls.get(), 2);
        }
    }
    #[test]
    fn curseforge_murmur_matches_an_upstream_ftb_fingerprint() {
        let bytes = include_bytes!("../../../fixtures/pack-auth/ftb-additions-client.toml");
        assert_eq!(hash_bytes(bytes, HashAlgorithm::Murmur2), "3334605560");
    }

    #[tokio::test]
    async fn sha1_length_and_digest_cover_the_same_stream() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("payload");
        for size in [0, 64 * 1024, 2 * 64 * 1024 + 17] {
            let data: Vec<_> = (0..size).map(|index| (index % 251) as u8).collect();
            tokio::fs::write(&path, &data).await.unwrap();
            let expected = crate::sha1_hex(&data);
            assert_eq!(
                sha1_file_and_size(&path).await.unwrap(),
                (expected.clone(), data.len() as u64)
            );
            assert_eq!(crate::sha1_file(&path).await.unwrap(), expected);
            assert_eq!(crate::sha1_file_blocking(&path).unwrap(), expected);
        }
    }

    #[tokio::test]
    async fn declared_hashes_match_known_vectors_and_streamed_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        tokio::fs::write(&file, b"hello world").await.unwrap();
        for (algorithm,expected) in [
            (HashAlgorithm::Sha1,"2aae6c35c94fcfb415dbe95f408b9ce91ee846ed"),
            (HashAlgorithm::Sha256,"b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"),
            (HashAlgorithm::Sha512,"309ecc489c12d6eb4cc40f50c902f2b4d0ed77ee511a7c7a9bcd3ca86d4cd86f989dd35bc5ff499670da34255b45b0cfd830e81f605dcf7dc5542e93ae9cd76f"),
            (HashAlgorithm::Md5,"5eb63bbbe01eeed093cb22bb8f5acdc3")
        ] {
            assert_eq!(hash_bytes(b"hello world",algorithm),expected);
            let hashed=hash_file(&file,algorithm).await.unwrap();
            assert_eq!(hashed.value,expected); assert_eq!(hashed.sha1,crate::sha1_hex(b"hello world"));
        }
        assert_eq!(
            hash_bytes(b"abc \t\n\r", HashAlgorithm::Murmur2),
            hash_bytes(b"abc", HashAlgorithm::Murmur2)
        );
        assert_eq!(
            hash_file(&file, HashAlgorithm::Murmur2)
                .await
                .unwrap()
                .value,
            hash_bytes(b"helloworld", HashAlgorithm::Murmur2)
        );
    }
}
