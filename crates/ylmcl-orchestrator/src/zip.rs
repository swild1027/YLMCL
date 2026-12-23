//! Bounded, validated ZIP reading for installer metadata and native libraries.
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

mod pack;
pub use pack::{
    ExtractedMember, MemberInspector, MemberReader, PackArchive, PackReadError, VerifiedPackSource,
    MAX_UNPACKED_BYTES,
};

const STREAM_BUFFER: usize = 256 * 1024;
const MAX_ENTRY_UNCOMPRESSED: usize = 512 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED: usize = 2 * 1024 * 1024 * 1024;

pub fn read_zip_entry(bytes: &[u8], wanted: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    find_zip_entry(bytes, wanted, max_bytes)?.ok_or_else(|| format!("zip entry {wanted} not found"))
}

pub fn find_zip_entry(
    bytes: &[u8],
    wanted: &str,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let meta = archive.metadata();
    for i in 0..meta.len() {
        let entry = meta.entry(i).map_err(|e| e.to_string())?;
        if entry.name().map_err(|e| e.to_string())?.replace('\\', "/") != wanted {
            continue;
        }
        let size = entry.size();
        if size > max_bytes as u64 {
            return Err(format!(
                "{wanted} declares {size} bytes uncompressed (limit {max_bytes})"
            ));
        }
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        let mut data = Vec::with_capacity(size as usize);
        let count = io::copy(&mut file.take(size + 1), &mut data).map_err(|e| e.to_string())?;
        if count != size {
            return Err(format!("uncompressed size mismatch for {wanted}"));
        }
        return Ok(Some(data));
    }
    Ok(None)
}

pub fn extract_zip(bytes: &[u8], destination: &Path, excludes: &[String]) -> Result<usize, String> {
    extract_reader(Cursor::new(bytes), destination, excludes)
}

pub(crate) fn extract_file(
    path: &Path,
    destination: &Path,
    excludes: &[String],
    sha1: Option<&str>,
) -> Result<usize, String> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // No writer, deletion or replacement during verify + extraction.
    }
    let mut source = options.open(path).map_err(|e| e.to_string())?;
    if let Some(expected) = sha1 {
        use sha1::{Digest, Sha1};
        #[cfg(not(windows))]
        {
            // A private snapshot prevents writes through an already-open Unix descriptor
            // from changing executable bytes between validation and decompression.
            let mut snapshot = tempfile::tempfile().map_err(|e| e.to_string())?;
            io::copy(&mut source, &mut snapshot).map_err(|e| e.to_string())?;
            snapshot.rewind().map_err(|e| e.to_string())?;
            source = snapshot;
        }
        let mut hash = Sha1::new();
        io::copy(
            &mut BufReader::with_capacity(STREAM_BUFFER, &mut source),
            &mut hash,
        )
        .map_err(|e| e.to_string())?;
        if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected) {
            return Err("native archive SHA-1 does not match".into());
        }
        source.rewind().map_err(|e| e.to_string())?;
    }
    extract_reader(
        BufReader::with_capacity(STREAM_BUFFER, source),
        destination,
        excludes,
    )
}

fn extract_reader<R: Read + Seek>(
    reader: R,
    destination: &Path,
    excludes: &[String],
) -> Result<usize, String> {
    let mut archive = ZipArchive::new(reader).map_err(|e| e.to_string())?;
    let meta = archive.metadata();
    if meta.has_duplicate_names() {
        return Err("duplicate native archive entries".into());
    }
    let mut total = 0u64;
    for i in 0..meta.len() {
        let entry = meta.entry(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
        safe_entry_path(&name)?;
        if entry.enclosed_name().is_none() || entry.is_symlink() {
            return Err(format!("unsafe zip entry path: {name}"));
        }
        if entry.size() > MAX_ENTRY_UNCOMPRESSED as u64 {
            return Err(format!(
                "ArchiveTooLarge: {name} declares {} bytes uncompressed",
                entry.size()
            ));
        }
        total += entry.size();
        if total > MAX_TOTAL_UNCOMPRESSED as u64 {
            return Err("ArchiveTooLarge: total uncompressed limit exceeded".into());
        }
    }
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    let mut extracted = 0;
    for i in 0..meta.len() {
        let entry = meta.entry(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
        if excludes.iter().any(|prefix| name.starts_with(prefix)) {
            continue;
        }
        let target = destination.join(safe_entry_path(&name)?);
        if name.ends_with('/') {
            fs::create_dir_all(target).map_err(|e| e.to_string())?;
            continue;
        }
        let dir = target.parent().ok_or("missing native directory")?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        let size = entry.size();
        let count = {
            let mut writer = io::BufWriter::with_capacity(STREAM_BUFFER, temp.as_file_mut());
            let count = io::copy(&mut file.take(size + 1), &mut writer)
                .map_err(|e| format!("{name}: {e}"))?;
            writer.flush().map_err(|e| e.to_string())?;
            count
        };
        if count != size {
            return Err(format!("uncompressed size mismatch for {name}"));
        }
        temp.flush().map_err(|e| e.to_string())?;
        ylmcl_storage::atomic::publish_staged_blocking(temp.into_temp_path(), &target)
            .map_err(|e| format!("{name}: {e}"))?;
        extracted += 1;
    }
    Ok(extracted)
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
        local.extend_from_slice(&u32_bytes(crc32fast::hash(content)));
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
        central.extend_from_slice(&u32_bytes(crc32fast::hash(content)));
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
        for index in 0..entries {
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
            let name = if index == 0 {
                NAME.to_owned()
            } else {
                format!("file{index:02}.dll")
            };
            central.extend_from_slice(name.as_bytes());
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

    #[cfg(windows)]
    #[test]
    fn extraction_can_publish_an_installer_member_beyond_win32_max_path() {
        let dir = temp_dir();
        let destination = dir.path().join("installer").join("x".repeat(54));
        let name = format!("maven/{}/{}/member.jar", "a".repeat(95), "b".repeat(95));
        let output = destination.join(&name);
        assert!(output.as_os_str().len() > 260);
        let archive = zip_stored(&name, b"verified installer payload");
        assert_eq!(extract_zip(&archive, &destination, &[]).unwrap(), 1);
        assert_eq!(
            std::fs::read(output).unwrap(),
            b"verified installer payload"
        );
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
