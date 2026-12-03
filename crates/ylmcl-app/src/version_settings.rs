//! Instance preferences live in the instance record. The cover remains a separate image.

use std::fs;
use std::path::{Path, PathBuf};
use ylmcl_contract::{CommandError, ErrorCode, VersionSettingsOverrides, VersionSettingsResponse};
use ylmcl_storage::{sha1_hex, write_atomic_blocking, FileLease};

fn storage_error(path: &Path, action: &str, error: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        ErrorCode::InstallFailed,
        format!("cannot {action} {}: {error}", path.display()),
    )
}

fn settings_file(data_dir: &Path, instance_id: &str) -> PathBuf {
    // The file name is a digest, so an id can never escape the settings
    // directory or collide through name sanitizing.
    let digest = sha1_hex(instance_id.as_bytes());
    data_dir
        .join("version-settings")
        .join(format!("{}.json", &digest[..16]))
}

pub(crate) fn cover_file(data_dir: &Path, instance_id: &str) -> PathBuf {
    settings_file(data_dir, instance_id).with_extension("png")
}

pub(crate) fn set_cover(
    data_dir: &Path,
    instance_id: &str,
    source: Option<&Path>,
) -> Result<(), CommandError> {
    use std::io::Read;
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    let path = cover_file(data_dir, instance_id);
    let Some(source) = source else {
        return match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(storage_error(&path, "remove cover", error)),
        };
    };
    let mut bytes = Vec::new();
    fs::File::open(source)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| storage_error(source, "read cover", error))?;
    if bytes.len() as u64 > MAX_BYTES || !crate::version_pools::is_cover_image(&bytes) {
        return Err(CommandError::invalid_argument(
            "请选择 8 MiB 以内的 PNG、JPEG、WebP 或 GIF 图片。",
        ));
    }
    write_atomic_blocking(&path, &bytes).map_err(|error| storage_error(&path, "write cover", error))
}

pub(crate) fn response(instance: &crate::instances::LoadedInstance) -> VersionSettingsResponse {
    VersionSettingsResponse {
        instance_id: instance.id().to_owned(),
        settings: instance.document.settings.clone(),
        updated_unix_ms: instance.document.updated_unix_ms,
    }
}

pub(crate) fn overrides(
    data_dir: &Path,
    instance_id: &str,
) -> Result<VersionSettingsOverrides, CommandError> {
    Ok(crate::instances::load(data_dir, instance_id)?
        .document
        .settings)
}

pub(crate) fn lock(data_dir: &Path, instance_id: &str) -> Result<FileLease, CommandError> {
    let file = settings_file(data_dir, instance_id).with_extension("lock");
    FileLease::try_acquire(&file, false)
        .map_err(|error| storage_error(&file, "lock", error))?
        .ok_or_else(|| CommandError::invalid_argument("version settings are being saved"))
}
