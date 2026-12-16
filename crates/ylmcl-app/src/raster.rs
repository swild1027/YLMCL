use std::{fs, io, io::Write, path::Path};

/// Publish a bounded, already validated image by content identity.
pub(crate) fn cache(data: &Path, bytes: &[u8]) -> io::Result<String> {
    let digest = ylmcl_storage::sha1_hex(bytes);
    let dir = data.join("cache/rasters");
    let target = dir.join(&digest);
    if !target.is_file() {
        fs::create_dir_all(&dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(bytes)?;
        if let Err(error) = ylmcl_storage::atomic::publish_new_file(temp, target) {
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error);
            }
        }
    }
    Ok(digest)
}
