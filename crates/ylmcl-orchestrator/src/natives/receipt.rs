//! Local evidence for the most recently published native tree. The receipt
//! travels with that tree through the existing swap and rollback, not through
//! a separate state database. It is never an authority for filesystem paths.
use super::{natives_error, natives_io_error};
use crate::OrchestratorError;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use ylmcl_download::CancelToken;

const NAME: &str = ".ylmcl-native-tree.json";
const RECIPE: u32 = 1;
const MAX_RECEIPT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_OUTPUTS: usize = 8192;

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct NativeInput {
    sha1: String,
    excludes: Vec<String>,
}

impl NativeInput {
    pub(crate) fn new(sha1: String, excludes: &[String]) -> Self {
        // The filter is any matching prefix; order and repetitions aren't
        // observable. The order of the archives themselves is observable.
        let mut excludes = excludes.to_vec();
        excludes.sort_unstable();
        excludes.dedup();
        Self { sha1, excludes }
    }
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Output {
    Directory,
    File { bytes: u64, sha256: String },
}

type Outputs = BTreeMap<String, Output>;

#[derive(Debug, Serialize, Deserialize)]
struct Receipt {
    recipe: u32,
    platform: String,
    // Ordered: two archives can intentionally write the same relative path.
    inputs: Vec<NativeInput>,
    outputs: Outputs,
}

pub(crate) struct Reused {
    pub(crate) files: usize,
    pub(crate) bytes: u64,
}

pub(crate) enum NativeTree {
    Untracked,
    Changed,
    Reusable(Reused),
}

fn platform() -> String {
    format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

/// A missing tree/entry is evidence of a cache miss. An inaccessible one is
/// not: propagate observation failures instead of swapping its directory.
fn observe<T>(
    path: &Path,
    operation: &str,
    value: io::Result<T>,
) -> Result<Option<T>, OrchestratorError> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(natives_io_error(path, operation, error)),
    }
}

pub(crate) fn check_reuse(
    destination: &Path,
    inputs: &[NativeInput],
    cancel: &CancelToken,
) -> Result<NativeTree, OrchestratorError> {
    let Some(meta) = observe(
        destination,
        "inspect the native tree",
        fs::symlink_metadata(destination),
    )?
    else {
        return Ok(NativeTree::Untracked);
    };
    if !meta.is_dir() || is_link(&meta) {
        if inputs.is_empty() {
            return Ok(NativeTree::Untracked);
        }
        return Err(natives_error(
            destination,
            "the native cache target is not a plain directory",
        ));
    }
    let path = destination.join(NAME);
    let Some(meta) = observe(
        &path,
        "inspect the native receipt",
        fs::symlink_metadata(&path),
    )?
    else {
        return Ok(NativeTree::Untracked);
    };
    if !meta.is_file() || is_link(&meta) || meta.len() > MAX_RECEIPT_BYTES {
        return Ok(NativeTree::Untracked);
    }
    let Some(file) = observe(&path, "open the native receipt", File::open(&path))? else {
        return Ok(NativeTree::Untracked);
    };
    let mut bytes = Vec::new();
    file.take(MAX_RECEIPT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| natives_io_error(&path, "read the native receipt", e))?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Ok(NativeTree::Untracked);
    }
    let Ok(receipt) = serde_json::from_slice::<Receipt>(&bytes) else {
        return Ok(NativeTree::Untracked);
    };
    if receipt.recipe != RECIPE {
        return Ok(NativeTree::Untracked);
    }
    if receipt.platform != platform()
        || receipt.inputs != inputs
        || receipt.outputs.len() > MAX_OUTPUTS
    {
        return Ok(NativeTree::Changed);
    }
    let Some(outputs) = observe_outputs(destination, Some(&receipt.outputs), cancel)? else {
        return Ok(NativeTree::Changed);
    };
    let (files, bytes) = outputs
        .values()
        .fold((0, 0u64), |(files, sum), value| match value {
            Output::Directory => (files, sum),
            Output::File { bytes, .. } => (files + 1, sum.saturating_add(*bytes)),
        });
    Ok(NativeTree::Reusable(Reused { files, bytes }))
}

/// Called only on the freshly generated private tree, before it can be
/// published. A native archive containing the reserved name still installs,
/// but cannot create a reusable receipt for that tree.
pub(crate) fn record_tree(
    staged: &Path,
    inputs: Vec<NativeInput>,
    cancel: &CancelToken,
) -> Result<(), OrchestratorError> {
    let path = staged.join(NAME);
    if observe(
        &path,
        "inspect the reserved native receipt name",
        fs::symlink_metadata(&path),
    )?
    .is_some()
    {
        return Ok(());
    }
    let Some(outputs) = observe_outputs(staged, None, cancel)? else {
        return Ok(());
    };
    let receipt = Receipt {
        recipe: RECIPE,
        platform: platform(),
        inputs,
        outputs,
    };
    let data = serde_json::to_vec(&receipt).map_err(|e| natives_error(&path, e))?;
    if data.len() as u64 > MAX_RECEIPT_BYTES {
        return Ok(());
    }
    let mut out = File::create_new(&path)
        .map_err(|e| natives_io_error(&path, "create the staged native receipt", e))?;
    out.write_all(&data)
        .and_then(|()| out.sync_all())
        .map_err(|e| natives_io_error(&path, "write the staged native receipt", e))
}

fn observe_outputs(
    root: &Path,
    expected: Option<&Outputs>,
    cancel: &CancelToken,
) -> Result<Option<Outputs>, OrchestratorError> {
    let mut found = BTreeMap::new();
    let mut directories = vec![PathBuf::new()];
    let changed = |path: &Path| {
        if expected.is_some() {
            Ok(None)
        } else {
            Err(natives_error(
                path,
                "a prepared native output disappeared or is not a plain file or directory",
            ))
        }
    };
    while let Some(relative_dir) = directories.pop() {
        let dir = root.join(&relative_dir);
        let Some(entries) = observe(&dir, "list native outputs", fs::read_dir(&dir))? else {
            return changed(&dir);
        };
        for entry in entries {
            if cancel.is_cancelled() {
                return Err(OrchestratorError::Cancelled);
            }
            let entry = entry.map_err(|e| natives_io_error(&dir, "inspect a native output", e))?;
            let relative = relative_dir.join(entry.file_name());
            if expected.is_some() && relative == Path::new(NAME) {
                continue;
            }
            if found.len() >= MAX_OUTPUTS {
                return Ok(None);
            }
            let Some(name) = relative.to_str() else {
                return Ok(None);
            };
            let name = name.replace(std::path::MAIN_SEPARATOR, "/");
            let witness = expected.and_then(|entries| entries.get(&name));
            if expected.is_some() && witness.is_none() {
                return Ok(None);
            }
            let path = entry.path();
            let Some(meta) = observe(
                &path,
                "inspect a native output",
                fs::symlink_metadata(&path),
            )?
            else {
                return changed(&path);
            };
            if is_link(&meta) {
                return changed(&path);
            }
            let output = if meta.is_dir() {
                directories.push(relative);
                Output::Directory
            } else if meta.is_file() {
                let bytes = meta.len();
                if witness.is_some_and(
                    |file| !matches!(file, Output::File { bytes: size, .. } if *size == bytes),
                ) {
                    return Ok(None);
                }
                let Some(sha256) = observe(
                    &path,
                    "hash a native output",
                    ylmcl_storage::copy_hash::sha256_file(&path),
                )?
                else {
                    return changed(&path);
                };
                Output::File { bytes, sha256 }
            } else {
                return changed(&path);
            };
            if witness.is_some_and(|prior| *prior != output) {
                return Ok(None);
            }
            found.insert(name, output);
        }
    }
    Ok(expected
        .is_none_or(|prior| prior.len() == found.len())
        .then_some(found))
}
