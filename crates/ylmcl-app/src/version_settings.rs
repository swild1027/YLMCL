//! Per-version settings overrides.
//!
//! The document stores only explicit player choices, one file per stable
//! version identity. Absent fields mean "inherit" and are never rewritten into
//! defaults. Resolving the effective value (override > launcher default >
//! built-in default) and applying it to a launch belongs to the launch chain.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ylmcl_contract::{
    CommandError, ErrorCode, GetVersionSettingsRequest, SetVersionSettingsRequest,
    VersionSettingsOverrides, VersionSettingsResponse,
};
use ylmcl_storage::{sha1_hex, write_atomic_blocking, FileLease};

const SETTINGS_DIR: &str = "version-settings";
const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VersionSettingsDocument {
    schema_version: u32,
    instance_id: String,
    #[serde(default)]
    settings: VersionSettingsOverrides,
    #[serde(default)]
    updated_unix_ms: u64,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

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
        .join(SETTINGS_DIR)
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
    const MAX_BYTES: u64 = 2 * 1024 * 1024;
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
    if bytes.len() as u64 > MAX_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(CommandError::invalid_argument(
            "请选择 2 MiB 以内的 PNG 图片。",
        ));
    }
    write_atomic_blocking(&path, &bytes).map_err(|error| storage_error(&path, "write cover", error))
}

fn validate_instance_id(instance_id: &str) -> Result<(), CommandError> {
    if instance_id.trim().is_empty() {
        return Err(CommandError::invalid_argument(
            "instance_id must not be empty",
        ));
    }
    Ok(())
}

fn read_document(
    data_dir: &Path,
    instance_id: &str,
) -> Result<VersionSettingsDocument, CommandError> {
    validate_instance_id(instance_id)?;
    let file = settings_file(data_dir, instance_id);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(VersionSettingsDocument {
                schema_version: SETTINGS_SCHEMA_VERSION,
                instance_id: instance_id.to_string(),
                settings: VersionSettingsOverrides::default(),
                updated_unix_ms: 0,
                extra: BTreeMap::new(),
            })
        }
        Err(error) => return Err(storage_error(&file, "read version settings", error)),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
        CommandError::invalid_argument(format!(
            "version settings {} are not valid JSON ({error}); left unchanged",
            file.display()
        ))
    })?;
    let schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if schema != SETTINGS_SCHEMA_VERSION as u64 {
        return Err(CommandError::invalid_argument(format!(
            "version settings {} use unsupported schema_version {schema} (this build writes {SETTINGS_SCHEMA_VERSION}); left unchanged",
            file.display()
        )));
    }
    let document: VersionSettingsDocument = serde_json::from_value(value).map_err(|error| {
        CommandError::invalid_argument(format!(
            "version settings {} have an unknown shape ({error}); left unchanged",
            file.display()
        ))
    })?;
    if document.instance_id != instance_id {
        return Err(CommandError::invalid_argument(format!(
            "version settings {} belong to instance {}; refusing to read them as {}",
            file.display(),
            document.instance_id,
            instance_id
        )));
    }
    Ok(document)
}

pub(crate) fn get(
    data_dir: &Path,
    request: &GetVersionSettingsRequest,
) -> Result<VersionSettingsResponse, CommandError> {
    let document = read_document(data_dir, &request.instance_id)?;
    Ok(VersionSettingsResponse {
        instance_id: document.instance_id,
        settings: document.settings,
        updated_unix_ms: document.updated_unix_ms,
    })
}

pub(crate) fn overrides(
    data_dir: &Path,
    instance_id: &str,
) -> Result<VersionSettingsOverrides, CommandError> {
    Ok(read_document(data_dir, instance_id)?.settings)
}

pub(crate) fn lock(data_dir: &Path, instance_id: &str) -> Result<FileLease, CommandError> {
    validate_instance_id(instance_id)?;
    let file = settings_file(data_dir, instance_id).with_extension("lock");
    FileLease::try_acquire(&file, false)
        .map_err(|error| storage_error(&file, "lock", error))?
        .ok_or_else(|| CommandError::invalid_argument("version settings are being saved"))
}

pub(crate) fn set(
    data_dir: &Path,
    request: &SetVersionSettingsRequest,
) -> Result<VersionSettingsResponse, CommandError> {
    request.settings.validate()?;
    // Keep additive fields an older/newer writer may have left in the document.
    let mut document = read_document(data_dir, &request.instance_id)?;
    document.settings = request.settings.clone();
    document.updated_unix_ms = now_unix_ms();
    let file = settings_file(data_dir, &request.instance_id);
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot encode version settings: {error}"),
        )
    })?;
    write_atomic_blocking(&file, &bytes).map_err(|error| storage_error(&file, "write", error))?;
    Ok(VersionSettingsResponse {
        instance_id: document.instance_id,
        settings: document.settings,
        updated_unix_ms: document.updated_unix_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use ylmcl_contract::{GcSetting, MemorySetting};

    fn sample() -> VersionSettingsOverrides {
        VersionSettingsOverrides {
            display_name: Some("Shown name".to_string()),
            description: Some("note".to_string()),
            favorite: Some(true),
            category: None,
            isolation: Some(true),
            window_title: Some("YLMCL".to_string()),
            custom_info: Some("info".to_string()),
            java_path: Some(PathBuf::from("C:/java/bin/java.exe")),
            java_auto: None,
            memory: Some(MemorySetting::Fixed { megabytes: 2048 }),
            gc: Some(GcSetting::StandardG1),
            jvm_arguments: Some(vec!["-XX:+UseG1GC".to_string()]),
            game_arguments: None,
            pre_launch_command: Some("echo pre".to_string()),
            disable_mod_updates: Some(true),
            java_compat_warning: Some(false),
            pre_launch_file_check: Some(true),
            auto_join_server: None,
            login: Some(ylmcl_contract::VersionLogin::Offline),
        }
    }

    #[test]
    fn an_unsaved_version_reads_as_no_overrides() {
        let data = TempDir::new().unwrap();
        let response = get(
            data.path(),
            &GetVersionSettingsRequest {
                instance_id: "i-test".to_string(),
            },
        )
        .unwrap();
        assert_eq!(response.settings, VersionSettingsOverrides::default());
        assert_eq!(response.updated_unix_ms, 0);
    }

    #[test]
    fn saved_overrides_round_trip_and_replace_the_previous_document() {
        let data = TempDir::new().unwrap();
        let first = set(
            data.path(),
            &SetVersionSettingsRequest {
                instance_id: "i-test".to_string(),
                settings: sample(),
            },
        )
        .unwrap();
        assert!(first.updated_unix_ms > 0);
        assert_eq!(first.settings, sample());

        let second = set(
            data.path(),
            &SetVersionSettingsRequest {
                instance_id: "i-test".to_string(),
                settings: VersionSettingsOverrides {
                    isolation: Some(false),
                    ..Default::default()
                },
            },
        )
        .unwrap();
        assert_eq!(second.settings.isolation, Some(false));
        assert_eq!(second.settings.window_title, None);

        let reread = get(
            data.path(),
            &GetVersionSettingsRequest {
                instance_id: "i-test".to_string(),
            },
        )
        .unwrap();
        assert_eq!(reread.settings, second.settings);
    }

    #[test]
    fn invalid_overrides_are_rejected_before_any_file_is_written() {
        let data = TempDir::new().unwrap();
        let error = set(
            data.path(),
            &SetVersionSettingsRequest {
                instance_id: "i-test".to_string(),
                settings: VersionSettingsOverrides {
                    memory: Some(MemorySetting::Fixed { megabytes: 128 }),
                    ..Default::default()
                },
            },
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(!settings_file(data.path(), "i-test").exists());
    }

    #[test]
    fn a_document_that_belongs_to_another_instance_is_refused() {
        let data = TempDir::new().unwrap();
        set(
            data.path(),
            &SetVersionSettingsRequest {
                instance_id: "i-one".to_string(),
                settings: sample(),
            },
        )
        .unwrap();
        // Move the digest file to the other id's slot: the document still names
        // i-one, so reading it as i-two must fail instead of borrowing values.
        let first = settings_file(data.path(), "i-one");
        let second = settings_file(data.path(), "i-two");
        fs::rename(&first, &second).unwrap();
        let error = get(
            data.path(),
            &GetVersionSettingsRequest {
                instance_id: "i-two".to_string(),
            },
        )
        .unwrap_err();
        assert!(error.message.contains("i-one"), "{error}");
    }
}
