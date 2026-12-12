//! Read-only projection of an installation receipt. The caller authorizes
//! the owner and the index path; the download manager verifies the actual
//! donor against the independently requested hash and size.
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
};
use ylmcl_storage::FileHash;

#[derive(Deserialize)]
struct Receipt {
    owner: String,
    members: BTreeMap<String, Member>,
}
#[derive(Deserialize)]
struct Member {
    sha1: String,
    verified_upstream: Option<FileHash>,
}

pub fn donor_hints(
    index: &Path,
    owner: &str,
    wanted: &BTreeSet<FileHash>,
) -> Vec<(FileHash, PathBuf)> {
    const LIMIT: usize = 16 * 1024 * 1024;
    let read = || {
        let mut data = Vec::new();
        std::fs::File::open(index)
            .ok()?
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() > LIMIT {
            return None;
        }
        let receipt: Receipt = serde_json::from_slice(&data).ok()?;
        (receipt.owner == owner).then_some(receipt)
    };
    let Some(receipt) = read() else {
        return Vec::new();
    };
    receipt
        .members
        .into_iter()
        .filter(|(path, _)| ylmcl_core::pack_repair::eligible(path))
        .flat_map(|(path, m)| {
            std::iter::once(FileHash::sha1(m.sha1))
                .chain(m.verified_upstream)
                .filter(|hash| wanted.contains(hash))
                .map(move |hash| (hash, PathBuf::from(&path)))
        })
        .collect()
}
