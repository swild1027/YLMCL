//! Minimal, dependency-light ZIP extraction for native archives.
//!
//! Native jars are ordinary ZIP containers. This reader deliberately avoids a
//! full ZIP crate: it only needs stored/deflated entries and rejects paths that
//! escape the destination directory.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

const MAX_ENTRY_UNCOMPRESSED: usize = 512 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED: usize = 2 * 1024 * 1024 * 1024;

/// Read one entry by its exact archive name without writing anything.
///
/// Installer jars and `.mrpack` containers keep their metadata as a single
/// entry; callers that only need that document must not extract the whole
/// archive. `max_bytes` bounds the declared uncompressed size before any
/// allocation happens.
pub fn read_zip_entry(bytes: &[u8], wanted: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    find_zip_entry(bytes, wanted, max_bytes)?.ok_or_else(|| format!("zip entry {wanted} not found"))
}

/// Read optional metadata, distinguishing an absent entry from a broken archive.
pub fn find_zip_entry(
    bytes: &[u8],
    wanted: &str,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, String> {
    let (directory_offset, entry_count) = central_directory(bytes)?;
    let mut cursor = directory_offset;
    for _ in 0..entry_count {
        if u32_at(bytes, cursor)? != 0x0201_4b50 {
            return Err(format!("bad central directory signature at {cursor}"));
        }
        let method = u16_at(bytes, cursor + 10)?;
        let compressed_size = u32_at(bytes, cursor + 20)? as usize;
        let uncompressed_size = u32_at(bytes, cursor + 24)? as usize;
        let local_offset = u32_at(bytes, cursor + 42)? as usize;
        let (name, next) = central_entry_name(bytes, cursor)?;
        cursor = next;
        let name = String::from_utf8_lossy(name).replace('\\', "/");
        if name != wanted {
            continue;
        }
        if uncompressed_size > max_bytes {
            return Err(format!(
                "{wanted} declares {uncompressed_size} bytes uncompressed (limit {max_bytes})"
            ));
        }
        if method != 0 && method != 8 {
            return Err(format!(
                "unsupported zip compression method {method} for {name}"
            ));
        }
        if local_offset + 30 > bytes.len() || u32_at(bytes, local_offset)? != 0x0403_4b50 {
            return Err(format!("bad local header for {name}"));
        }
        let local_name_len = u16_at(bytes, local_offset + 26)? as usize;
        let local_extra_len = u16_at(bytes, local_offset + 28)? as usize;
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data_end = data_start
            .checked_add(compressed_size)
            .ok_or_else(|| "zip entry size overflow".to_string())?;
        if data_end > bytes.len() {
            return Err(format!("zip entry data out of bounds for {name}"));
        }
        let payload = &bytes[data_start..data_end];
        let data = if method == 0 {
            payload.to_vec()
        } else {
            let mut decoder =
                flate2::read::DeflateDecoder::new(payload).take(uncompressed_size as u64 + 1);
            let mut output = Vec::with_capacity(uncompressed_size);
            decoder
                .read_to_end(&mut output)
                .map_err(|source| format!("inflate {name}: {source}"))?;
            output
        };
        if data.len() != uncompressed_size {
            return Err(format!(
                "uncompressed size mismatch for {name}: {} != {uncompressed_size}",
                data.len()
            ));
        }
        return Ok(Some(data));
    }
    Ok(None)
}

/// List archive names without opening or extracting the corresponding payloads.
pub fn zip_entry_names(bytes: &[u8]) -> Result<Vec<String>, String> {
    let (mut cursor, entry_count) = central_directory(bytes)?;
    let mut names = Vec::with_capacity(entry_count);
    for _ in 0..entry_count {
        if u32_at(bytes, cursor)? != 0x0201_4b50 {
            return Err(format!("bad central directory signature at {cursor}"));
        }
        let (name, next) = central_entry_name(bytes, cursor)?;
        names.push(String::from_utf8_lossy(name).replace('\\', "/"));
        cursor = next;
    }
    Ok(names)
}

fn central_entry_name(bytes: &[u8], cursor: usize) -> Result<(&[u8], usize), String> {
    let name_len = u16_at(bytes, cursor + 28)? as usize;
    let extra_len = u16_at(bytes, cursor + 30)? as usize;
    let comment_len = u16_at(bytes, cursor + 32)? as usize;
    let name_end = cursor + 46 + name_len;
    let name = bytes
        .get(cursor + 46..name_end)
        .ok_or_else(|| "zip entry name out of bounds".to_string())?;
    Ok((name, name_end + extra_len + comment_len))
}

fn central_directory(bytes: &[u8]) -> Result<(usize, usize), String> {
    let eocd =
        find_eocd(bytes).ok_or_else(|| "zip end of central directory not found".to_string())?;
    if bytes.len() < eocd + 22 {
        return Err("truncated zip end of central directory".to_string());
    }
    let entry_count = u16_at(bytes, eocd + 10)? as usize;
    let directory_size = u32_at(bytes, eocd + 12)? as usize;
    let directory_offset = u32_at(bytes, eocd + 16)? as usize;
    if directory_offset
        .checked_add(directory_size)
        .is_none_or(|end| end > bytes.len())
    {
        return Err("zip central directory out of bounds".to_string());
    }

    Ok((directory_offset, entry_count))
}

pub fn extract_zip(bytes: &[u8], destination: &Path, excludes: &[String]) -> Result<usize, String> {
    let (directory_offset, entry_count) = central_directory(bytes)?;
    check_declared_sizes(bytes, directory_offset, entry_count)?;

    std::fs::create_dir_all(destination).map_err(|source| source.to_string())?;
    let mut cursor = directory_offset;
    let mut extracted = 0usize;
    for _ in 0..entry_count {
        if u32_at(bytes, cursor)? != 0x0201_4b50 {
            return Err(format!("bad central directory signature at {cursor}"));
        }
        let method = u16_at(bytes, cursor + 10)?;
        let compressed_size = u32_at(bytes, cursor + 20)? as usize;
        let uncompressed_size = u32_at(bytes, cursor + 24)? as usize;
        let name_len = u16_at(bytes, cursor + 28)? as usize;
        let extra_len = u16_at(bytes, cursor + 30)? as usize;
        let comment_len = u16_at(bytes, cursor + 32)? as usize;
        let local_offset = u32_at(bytes, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > bytes.len() {
            return Err("zip entry name out of bounds".to_string());
        }
        let name = String::from_utf8_lossy(&bytes[name_start..name_end]).replace('\\', "/");
        cursor = name_end + extra_len + comment_len;

        let relative = safe_entry_path(&name)?;
        if relative.as_os_str().is_empty() || name.ends_with('/') {
            std::fs::create_dir_all(destination.join(&relative))
                .map_err(|source| source.to_string())?;
            continue;
        }
        if excludes
            .iter()
            .any(|exclude| name.starts_with(exclude) || name == *exclude)
        {
            continue;
        }
        if method != 0 && method != 8 {
            return Err(format!(
                "unsupported zip compression method {method} for {name}"
            ));
        }

        if local_offset + 30 > bytes.len() || u32_at(bytes, local_offset)? != 0x0403_4b50 {
            return Err(format!("bad local header for {name}"));
        }
        let local_name_len = u16_at(bytes, local_offset + 26)? as usize;
        let local_extra_len = u16_at(bytes, local_offset + 28)? as usize;
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data_end = data_start
            .checked_add(compressed_size)
            .ok_or_else(|| "zip entry size overflow".to_string())?;
        if data_end > bytes.len() {
            return Err(format!("zip entry data out of bounds for {name}"));
        }
        let payload = &bytes[data_start..data_end];
        let data = if method == 0 {
            payload.to_vec()
        } else {
            let mut decoder =
                flate2::read::DeflateDecoder::new(payload).take(uncompressed_size as u64 + 1);
            let mut output = Vec::with_capacity(uncompressed_size);
            decoder
                .read_to_end(&mut output)
                .map_err(|source| format!("inflate {name}: {source}"))?;
            output
        };
        if data.len() != uncompressed_size {
            return Err(format!(
                "uncompressed size mismatch for {name}: {} != {uncompressed_size}",
                data.len()
            ));
        }
        let target = destination.join(&relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|source| source.to_string())?;
        }
        let temp = target.with_extension(format!("ylmcl-tmp-{}", std::process::id()));
        std::fs::write(&temp, &data).map_err(|source| source.to_string())?;
        ylmcl_storage::atomic::atomic_replace_blocking(&temp, &target)
            .map_err(|source| source.to_string())?;
        extracted += 1;
    }
    Ok(extracted)
}

fn check_declared_sizes(
    bytes: &[u8],
    directory_offset: usize,
    entry_count: usize,
) -> Result<(), String> {
    let mut cursor = directory_offset;
    let mut total = 0usize;
    for _ in 0..entry_count {
        if u32_at(bytes, cursor)? != 0x0201_4b50 {
            return Err(format!("bad central directory signature at {cursor}"));
        }
        let uncompressed_size = u32_at(bytes, cursor + 24)? as usize;
        let name_len = u16_at(bytes, cursor + 28)? as usize;
        let extra_len = u16_at(bytes, cursor + 30)? as usize;
        let comment_len = u16_at(bytes, cursor + 32)? as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        let Some(name_bytes) = bytes.get(name_start..name_end) else {
            return Err("zip entry name out of bounds".to_string());
        };
        let name = String::from_utf8_lossy(name_bytes);
        if uncompressed_size > MAX_ENTRY_UNCOMPRESSED {
            return Err(format!(
                "ArchiveTooLarge: {name} declares {uncompressed_size} bytes uncompressed (limit {MAX_ENTRY_UNCOMPRESSED})"
            ));
        }
        total = total
            .checked_add(uncompressed_size)
            .ok_or_else(|| "ArchiveTooLarge: uncompressed total overflow".to_string())?;
        if total > MAX_TOTAL_UNCOMPRESSED {
            return Err(format!(
                "ArchiveTooLarge: archive declares {total} bytes uncompressed (limit {MAX_TOTAL_UNCOMPRESSED})"
            ));
        }
        cursor = name_end + extra_len + comment_len;
    }
    Ok(())
}

fn safe_entry_path(name: &str) -> Result<PathBuf, String> {
    let path = Path::new(name);
    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => safe.push(part),
            Component::CurDir => {}
            _ => return Err(format!("unsafe zip entry path: {name}")),
        }
    }
    Ok(safe)
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let start = bytes.len().saturating_sub(65_557);
    (start..=bytes.len() - 22)
        .rev()
        .find(|offset| u32_at(bytes, *offset).ok() == Some(0x0605_4b50))
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| "zip read out of bounds".to_string())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "zip read out of bounds".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[cfg(test)]
mod tests {
    use super::{extract_zip, read_zip_entry, MAX_ENTRY_UNCOMPRESSED, MAX_TOTAL_UNCOMPRESSED};
    use std::path::Path;

    fn u16_bytes(value: u16) -> [u8; 2] {
        value.to_le_bytes()
    }

    fn u32_bytes(value: u32) -> [u8; 4] {
        value.to_le_bytes()
    }

    fn zip_stored(name: &str, content: &[u8]) -> Vec<u8> {
        let mut local = Vec::new();
        local.extend_from_slice(&u32_bytes(0x0403_4b50));
        local.extend_from_slice(&u16_bytes(20));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u32_bytes(0));
        local.extend_from_slice(&u32_bytes(content.len() as u32));
        local.extend_from_slice(&u32_bytes(content.len() as u32));
        local.extend_from_slice(&u16_bytes(name.len() as u16));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(name.as_bytes());
        local.extend_from_slice(content);

        let mut central = Vec::new();
        central.extend_from_slice(&u32_bytes(0x0201_4b50));
        central.extend_from_slice(&u16_bytes(20));
        central.extend_from_slice(&u16_bytes(20));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u32_bytes(0));
        central.extend_from_slice(&u32_bytes(content.len() as u32));
        central.extend_from_slice(&u32_bytes(content.len() as u32));
        central.extend_from_slice(&u16_bytes(name.len() as u16));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u16_bytes(0));
        central.extend_from_slice(&u32_bytes(0));
        central.extend_from_slice(&u32_bytes(0));
        central.extend_from_slice(name.as_bytes());

        let directory_offset = local.len();
        let mut bytes = local;
        bytes.extend_from_slice(&central);
        bytes.extend_from_slice(&u32_bytes(0x0605_4b50));
        bytes.extend_from_slice(&u16_bytes(0));
        bytes.extend_from_slice(&u16_bytes(0));
        bytes.extend_from_slice(&u16_bytes(1));
        bytes.extend_from_slice(&u16_bytes(1));
        bytes.extend_from_slice(&u32_bytes(central.len() as u32));
        bytes.extend_from_slice(&u32_bytes(directory_offset as u32));
        bytes.extend_from_slice(&u16_bytes(0));
        bytes
    }

    #[test]
    fn one_entry_is_read_without_extracting_the_archive() {
        let archive = zip_stored("install_profile.json", b"{\"spec\":1}");
        assert_eq!(
            read_zip_entry(&archive, "install_profile.json", 1024).unwrap(),
            b"{\"spec\":1}"
        );
        let missing = read_zip_entry(&archive, "version.json", 1024).unwrap_err();
        assert!(missing.contains("not found"), "{missing}");
        let too_large = read_zip_entry(&archive, "install_profile.json", 4).unwrap_err();
        assert!(too_large.contains("declares 10 bytes"), "{too_large}");
    }

    fn zip_declaring(entries: usize, uncompressed_size: u32) -> Vec<u8> {
        const NAME: &str = "native.dll";
        let mut local = Vec::new();
        local.extend_from_slice(&u32_bytes(0x0403_4b50));
        local.extend_from_slice(&u16_bytes(20));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(&u32_bytes(0));
        local.extend_from_slice(&u32_bytes(0));
        local.extend_from_slice(&u32_bytes(uncompressed_size));
        local.extend_from_slice(&u16_bytes(NAME.len() as u16));
        local.extend_from_slice(&u16_bytes(0));
        local.extend_from_slice(NAME.as_bytes());

        let mut central = Vec::new();
        for _ in 0..entries {
            central.extend_from_slice(&u32_bytes(0x0201_4b50));
            central.extend_from_slice(&u16_bytes(20));
            central.extend_from_slice(&u16_bytes(20));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u32_bytes(0));
            central.extend_from_slice(&u32_bytes(0));
            central.extend_from_slice(&u32_bytes(uncompressed_size));
            central.extend_from_slice(&u16_bytes(NAME.len() as u16));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u16_bytes(0));
            central.extend_from_slice(&u32_bytes(0));
            central.extend_from_slice(&u32_bytes(0));
            central.extend_from_slice(NAME.as_bytes());
        }

        let directory_offset = local.len();
        let mut bytes = local;
        bytes.extend_from_slice(&central);
        bytes.extend_from_slice(&u32_bytes(0x0605_4b50));
        bytes.extend_from_slice(&u16_bytes(0));
        bytes.extend_from_slice(&u16_bytes(0));
        bytes.extend_from_slice(&u16_bytes(entries as u16));
        bytes.extend_from_slice(&u16_bytes(entries as u16));
        bytes.extend_from_slice(&u32_bytes(central.len() as u32));
        bytes.extend_from_slice(&u32_bytes(directory_offset as u32));
        bytes.extend_from_slice(&u16_bytes(0));
        bytes
    }

    fn temp_dir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    #[test]
    fn a_single_entry_over_the_limit_is_rejected_before_allocating() {
        let dir = temp_dir();
        let archive = zip_declaring(1, MAX_ENTRY_UNCOMPRESSED as u32 + 1);
        let error = extract_zip(&archive, dir.path(), &[]).unwrap_err();
        assert!(error.contains("ArchiveTooLarge"), "{error}");
        assert!(error.contains("native.dll"), "{error}");
    }

    #[test]
    fn cumulative_declared_size_over_the_limit_is_rejected() {
        let dir = temp_dir();
        let per_entry = 500 * 1024 * 1024_u32;
        assert!((per_entry as usize) < MAX_ENTRY_UNCOMPRESSED);
        let archive = zip_declaring(5, per_entry);
        let error = extract_zip(&archive, dir.path(), &[]).unwrap_err();
        assert!(error.contains("ArchiveTooLarge"), "{error}");
        assert!(error.contains("uncompressed"), "{error}");
        assert!(MAX_TOTAL_UNCOMPRESSED > per_entry as usize * 4);
    }
}
