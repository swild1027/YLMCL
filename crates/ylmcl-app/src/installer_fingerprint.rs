//! Cache only the reviewed Forge client processors and a fully readable, pinned Java image.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use ylmcl_download::CancelToken;
use ylmcl_orchestrator::installer::{InstallerProfile, InstallerSide};

pub(crate) fn key(
    java: &Path,
    installer: &str,
    base: &serde_json::Value,
    profile: &InstallerProfile,
    cancel: &CancelToken,
) -> Option<String> {
    let steps = profile.steps_for(InstallerSide::Client);
    let reviewed = !steps.is_empty()
        && steps.iter().all(|p| {
            matches!(
                p.jar.as_str(),
                "net.minecraftforge:installertools:1.3.0"
                    | "net.minecraftforge:jarsplitter:1.1.4"
                    | "net.minecraftforge:ForgeAutoRenamingTool:0.1.22:all"
                    | "net.minecraftforge:binarypatcher:1.1.1"
            )
        });
    if !reviewed
        || !cfg!(windows)
        || [
            "JAVA_TOOL_OPTIONS",
            "_JAVA_OPTIONS",
            "JDK_JAVA_OPTIONS",
            "CLASSPATH",
        ]
        .iter()
        .any(|var| std::env::var_os(var).is_some_and(|s| !s.is_empty()))
    {
        return None;
    }
    let java = java.canonicalize().ok()?;
    let home = java.parent()?.parent()?;
    if !home.join("release").is_file() || !home.join("lib/modules").is_file() {
        return None;
    }
    let mut hash = Sha256::new();
    let recipe = serde_json::to_vec(&(
        "forge-client-reuse-1",
        installer,
        base,
        std::env::consts::OS,
        std::env::consts::ARCH,
        java.to_str()?,
        std::env::var("LANG").ok(),
        std::env::var("LC_ALL").ok(),
        std::env::var("TZ").ok(),
    ))
    .ok()?;
    hash.update((recipe.len() as u64).to_le_bytes());
    hash.update(recipe);
    // Hash the whole image, including native libraries and configuration. Opaque/reparse
    // entries and oversized custom JDKs make this run ineligible for the cache.
    let mut pending = vec![PathBuf::new()];
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut entries = 0;
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(home.join(&dir)).ok()? {
            if cancel.is_cancelled() {
                return None;
            }
            entries += 1;
            if entries > 32768 {
                return None;
            }
            let item = item.ok()?;
            let name = dir.join(item.file_name());
            let meta = fs::symlink_metadata(item.path()).ok()?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return None;
            }
            if meta.is_dir() {
                pending.push(name);
            } else if meta.is_file() {
                total = total.checked_add(meta.len())?;
                if total > 2 * 1024 * 1024 * 1024 {
                    return None;
                }
                files.push((name, meta.len()));
            } else {
                return None;
            }
        }
    }
    files.sort_unstable();
    let mut buffer = vec![0u8; 128 * 1024];
    for (relative, size) in files {
        let name = relative.to_str()?.as_bytes();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
        hash.update(size.to_le_bytes());
        let mut file = fs::File::open(home.join(&relative)).ok()?;
        let mut actual = 0u64;
        loop {
            if cancel.is_cancelled() {
                return None;
            }
            let n = file.read(&mut buffer).ok()?;
            if n == 0 {
                break;
            }
            actual += n as u64;
            if actual > size {
                return None;
            }
            hash.update(&buffer[..n]);
        }
        if actual != size {
            return None;
        }
    }
    Some(format!("{:x}", hash.finalize()))
}
