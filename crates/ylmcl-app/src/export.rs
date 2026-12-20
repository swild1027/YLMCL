//! Basic version ZIP export.
//!
//! One archive: a manifest with the version's game/loader facts, the enabled
//! Mods, and the `config/` tree. Worlds, saves, logs, caches and launcher state
//! are never included. The archive is written uncompressed (stored) with a
//! shared ZIP writer, then published by one rename in the chosen directory.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use ylmcl_contract::{
    CommandError, ErrorCode, ExportVersionLaunchScriptRequest, ExportVersionLaunchScriptResponse,
    ExportVersionZipRequest, ExportVersionZipResponse, LocalModRow, ResourceReceipt,
    EXPORT_ENTRY_LIMIT, EXPORT_MANIFEST_ENTRY, EXPORT_TOTAL_LIMIT_BYTES,
};

use crate::{resource_install, AppService};

pub(crate) mod migration;

const CONFIG_DIR: &str = "config";
const CMD_LINE_LIMIT: usize = 8191;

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

fn invalid_argument(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::InvalidArgument, message)
}

/// Batch expands `%name%` before it interprets quotes, so every literal
/// percent inside an inserted path must be doubled. `!` stays literal because
/// the generated script disables delayed expansion even when the caller
/// enabled it.
fn cmd_value(value: &str) -> String {
    value.replace('%', "%%")
}

fn launch_script_text(
    launcher: &Path,
    data_dir: &Path,
    instance: &str,
) -> Result<String, CommandError> {
    let path_text = |path: &Path| {
        path.to_str()
            .filter(|s| !s.chars().any(|ch| ch == '"' || ch.is_control()))
            .map(str::to_owned)
            .ok_or_else(|| invalid_argument("此路径无法写入 Windows 启动脚本。"))
    };
    let launcher = path_text(launcher)?;
    let mut profile = path_text(data_dir)?;
    let unicode = !launcher.is_ascii() || !profile.is_ascii();
    // CreateProcess's argument parser treats backslashes before a quote as
    // escapes. This matters if the profile is itself a volume or share root.
    let trailing = profile.bytes().rev().take_while(|b| *b == b'\\').count();
    profile.extend(std::iter::repeat_n('\\', trailing));
    let launcher = cmd_value(&launcher);
    let profile = cmd_value(&profile);
    let command = format!("\"{launcher}\" --launch-instance={instance} --data-dir=\"{profile}\"");
    if command.encode_utf16().count() > CMD_LINE_LIMIT {
        return Err(invalid_argument("路径过长，无法生成 Windows 启动脚本。"));
    }
    let mut script =
        String::from("@echo off\r\nsetlocal DisableDelayedExpansion\r\nset \"ERRORLEVEL=\"\r\n");
    if unicode {
        // Read the non-ASCII literals under UTF-8, but don't leave the caller
        // or the supervised JVM running under a modified console code page.
        script.push_str(concat!(
            "set \"_YLMCL_CP=\"\r\n",
            "for /f \"tokens=2 delims=:\" %%p in ('\"%SystemRoot%\\System32\\chcp.com\"') do set \"_YLMCL_CP=%%p\"\r\n",
            "if not defined _YLMCL_CP exit /b 1\r\n",
            "\"%SystemRoot%\\System32\\chcp.com\" 65001 >nul || exit /b 1\r\n",
        ));
        script.push_str(&format!(
            "set \"_YLMCL_EXE={launcher}\"\r\nset \"_YLMCL_PROFILE={profile}\"\r\n\"%SystemRoot%\\System32\\chcp.com\" %_YLMCL_CP% >nul || exit /b 1\r\n\"%_YLMCL_EXE%\" --launch-instance={instance} --data-dir=\"%_YLMCL_PROFILE%\"\r\n"
        ));
    } else {
        script.push_str(&command);
        script.push_str("\r\n");
    }
    script.push_str("exit /b %ERRORLEVEL%\r\n");
    Ok(script)
}

// Stored data stays streaming. The shared ZIP crate owns headers and CRC;
// this owner enforces the product's byte budget and publication boundary.
struct StoredArchive {
    zip: zip::ZipWriter<File>,
    bytes: u64,
    buffer: Box<[u8]>,
}

impl StoredArchive {
    fn new(file: File) -> Self {
        Self {
            zip: zip::ZipWriter::new(file),
            bytes: 0,
            buffer: vec![0; 64 * 1024].into_boxed_slice(),
        }
    }

    fn start(&mut self, name: &str, size: u64) -> Result<(), CommandError> {
        self.zip
            .start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .large_file(size >= u32::MAX as u64)
                    .last_modified_time(zip::DateTime::default()),
            )
            .map_err(|error| storage_error(Path::new(name), "write archive entry", error))
    }

    fn add_bytes(&mut self, name: &str, data: &[u8]) -> Result<(), CommandError> {
        self.start(name, data.len() as u64)?;
        self.zip
            .write_all(data)
            .map_err(|error| storage_error(Path::new(name), "write", error))?;
        self.bytes += data.len() as u64;
        Ok(())
    }

    fn add_file(&mut self, name: &str, path: &Path) -> Result<(), CommandError> {
        self.add_file_with_limit(name, path, EXPORT_TOTAL_LIMIT_BYTES)
    }

    fn add_file_with_limit(
        &mut self,
        name: &str,
        path: &Path,
        limit: u64,
    ) -> Result<(), CommandError> {
        self.add_checked(name, path, limit, None)
    }

    fn add_checked(
        &mut self,
        name: &str,
        path: &Path,
        limit: u64,
        expected: Option<&[u8; 32]>,
    ) -> Result<(), CommandError> {
        use sha2::Digest;
        let mut digest = expected.map(|_| sha2::Sha256::new());
        let mut source = File::open(path).map_err(|error| storage_error(path, "read", error))?;
        let before = source
            .metadata()
            .map_err(|error| storage_error(path, "stat export file", error))?;
        let size = before.len();
        if self.bytes.saturating_add(size) > limit {
            return Err(invalid_argument(format!(
                "the export exceeds the {limit} byte limit at {}",
                path.display()
            )));
        }
        self.start(name, size)?;
        let mut remaining = size;
        loop {
            let read = source
                .read(&mut self.buffer)
                .map_err(|error| storage_error(path, "read", error))?;
            if read == 0 {
                if remaining == 0 {
                    break;
                }
                return Err(invalid_argument(format!(
                    "{} changed while exporting ({} bytes read, {size} expected)",
                    path.display(),
                    size - remaining
                )));
            }
            // A file growing after metadata was read cannot exceed the budget,
            // even in the temporary unpublished file.
            remaining = remaining.checked_sub(read as u64).ok_or_else(|| {
                invalid_argument(format!(
                    "{} changed while exporting (grew past {size} bytes)",
                    path.display()
                ))
            })?;
            if let Some(hash) = &mut digest {
                hash.update(&self.buffer[..read]);
            }
            self.zip
                .write_all(&self.buffer[..read])
                .map_err(|error| storage_error(path, "write", error))?;
        }
        let after = source
            .metadata()
            .map_err(|error| storage_error(path, "stat export file", error))?;
        if before.modified().ok() != after.modified().ok() || size != after.len() {
            return Err(invalid_argument(format!(
                "{} 在导出时发生更改，请关闭正在使用它的程序再试。",
                path.display()
            )));
        }
        if let (Some(hash), Some(expected)) = (digest, expected) {
            if &<[u8; 32]>::from(hash.finalize()) != expected {
                return Err(invalid_argument(format!("{name} 已改变，请重新预览。")));
            }
        }
        self.bytes += size;
        Ok(())
    }

    fn finish(self) -> Result<(), CommandError> {
        self.zip
            .finish()
            .map_err(|error| storage_error(Path::new("<zip>"), "finish archive", error))?
            .flush()
            .map_err(|error| storage_error(Path::new("<zip>"), "flush", error))
    }
}

// ---------------------------------------------------------------------------
// Collection
// ---------------------------------------------------------------------------

fn manifest_for(
    instance: &ylmcl_contract::InstanceSummary,
    rows: &[LocalModRow],
    receipts: &[ResourceReceipt],
) -> Vec<u8> {
    let game_version = instance.game_version().unwrap_or_default();
    let mods: Vec<serde_json::Value> = rows
        .iter()
        .filter(|row| row.enabled)
        .map(|row| {
            let receipt = receipts
                .iter()
                .find(|receipt| receipt.file_name.eq_ignore_ascii_case(&row.file_name));
            json!({
                "file_name": row.file_name,
                "relative_path": row.relative_path,
                "sha1": row.sha1,
                "metadata": row.metadata,
                "managed": row.managed,
                "source_id": row.source_id,
                "project_id": row.project_id,
                "version_id": row.version_id,
                "file_id": row.file_id,
                "receipt_sha1": receipt.map(|receipt| receipt.sha1.clone()),
            })
        })
        .collect();
    let manifest = json!({
        "format": EXPORT_MANIFEST_ENTRY,
        "schema_version": 1,
        "instance_id": instance.id,
        "name": instance.name,
        "minecraft_version": game_version,
        "components": instance.components,
        "created_unix_ms": now_unix_ms(),
        "mods": mods,
        "config_included": true,
        "excluded": ["saves", "logs", "cache", "launcher state", "disabled Mods"],
    });
    serde_json::to_vec_pretty(&manifest).unwrap_or_default()
}

fn collect_config(
    writable: &Path,
    files: &mut Vec<(String, PathBuf)>,
    skipped: &mut Vec<String>,
) -> Result<(), CommandError> {
    let config = writable.join(CONFIG_DIR);
    if !config.is_dir() {
        return Ok(());
    }
    let mut pending = vec![config.clone()];
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                skipped.push(format!("{}: {error}", dir.display()));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                skipped.push(format!("{}: unreadable entry type", path.display()));
                continue;
            };
            if file_type.is_symlink() {
                skipped.push(format!(
                    "{}: directory link is not exported",
                    path.display()
                ));
                continue;
            }
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let Ok(relative) = path.strip_prefix(writable) else {
                skipped.push(format!(
                    "{}: outside the writable directory",
                    path.display()
                ));
                continue;
            };
            let name = zip_name(relative);
            files.push((name, path));
        }
    }
    Ok(())
}

fn zip_name(relative: &Path) -> String {
    let mut name = String::with_capacity(relative.as_os_str().len());
    for part in relative.components() {
        if let Component::Normal(part) = part {
            if !name.is_empty() {
                name.push('/');
            }
            name.push_str(&part.to_string_lossy());
        }
    }
    name
}

fn publish_export(
    temp: tempfile::NamedTempFile,
    target: &Path,
    replace: bool,
) -> Result<(), CommandError> {
    temp.as_file()
        .sync_all()
        .map_err(|e| storage_error(target, "sync", e))?;
    if replace {
        ylmcl_storage::atomic::publish_replacing_file(temp, target)
    } else {
        ylmcl_storage::atomic::publish_new_file(temp, target)
    }
    .map_err(|e| storage_error(target, "publish", e))?;
    Ok(())
}

impl AppService {
    /// Build the basic ZIP for one installed version and publish it at the
    /// chosen path. Affected files are read from the same writable directory
    /// the Mod list uses; nothing in the launcher's own state is included.
    pub fn export_version_zip(
        &self,
        request: ExportVersionZipRequest,
    ) -> Result<ExportVersionZipResponse, CommandError> {
        if request.target_path.as_os_str().is_empty() {
            return Err(invalid_argument("a target path is required"));
        }
        let data_dir = self.require_data_dir()?;
        let instance = self.instance(&request.instance_id)?;
        let dirs = resource_install::resource_root(data_dir, &request.instance_id)?;
        let root = dirs.root;
        let writable = dirs.writable;
        let target = std::path::absolute(&request.target_path)
            .unwrap_or_else(|_| request.target_path.clone());
        if target.is_dir() {
            return Err(invalid_argument(format!(
                "{} is a directory; choose a file path",
                target.display()
            )));
        }
        if target.exists() && !request.overwrite {
            return Err(invalid_argument(format!(
                "{} already exists; allow replacing it explicitly",
                target.display()
            )));
        }
        let parent = target
            .parent()
            .ok_or_else(|| invalid_argument("the target path has no parent directory"))?;
        fs::create_dir_all(parent).map_err(|error| storage_error(parent, "create", error))?;

        let rows = crate::mods::collect_rows(data_dir, &request.instance_id)?.rows;
        let receipts = resource_install::instance_receipts(data_dir, &request.instance_id, &root);
        let manifest = manifest_for(&instance, &rows, &receipts);
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        for row in rows.iter().filter(|row| row.enabled) {
            let path = root.join(&row.relative_path);
            if path.is_file() {
                files.push((format!("mods/{}", row.file_name), path));
            } else {
                skipped.push(format!(
                    "{}: enabled Mod file is missing",
                    row.relative_path
                ));
            }
        }
        collect_config(&writable, &mut files, &mut skipped)?;
        if files.len() + 1 > EXPORT_ENTRY_LIMIT {
            return Err(invalid_argument(format!(
                "the export has more than {EXPORT_ENTRY_LIMIT} entries; reduce the config tree"
            )));
        }

        let temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|e| storage_error(parent, "create temporary export", e))?;
        let mut writer = StoredArchive::new(
            temp.reopen()
                .map_err(|e| storage_error(parent, "open temporary export", e))?,
        );
        writer.add_bytes(EXPORT_MANIFEST_ENTRY, &manifest)?;
        for (name, path) in &files {
            writer.add_file(name, path)?;
        }
        writer.finish()?;
        let bytes = temp
            .as_file()
            .metadata()
            .map_err(|e| storage_error(&target, "stat archive", e))?
            .len();
        publish_export(temp, &target, request.overwrite)?;
        Ok(ExportVersionZipResponse {
            instance_id: request.instance_id,
            path: target,
            entries: files.len() + 1,
            bytes,
            skipped,
        })
    }

    /// Write a `.cmd` that starts one installed version through the launcher's
    /// native entry. The launcher path is the running executable and the data
    /// directory is this service's store, so the shell only picks the save
    /// location and the version to start.
    pub fn export_version_launch_script(
        &self,
        request: ExportVersionLaunchScriptRequest,
    ) -> Result<ExportVersionLaunchScriptResponse, CommandError> {
        if request.target_path.as_os_str().is_empty() {
            return Err(invalid_argument("a target path is required"));
        }
        let data_dir = self.require_data_dir()?;
        self.instance(&request.instance_id)?;
        let target = std::path::absolute(&request.target_path)
            .unwrap_or_else(|_| request.target_path.clone());
        let is_cmd = target
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.eq_ignore_ascii_case("cmd"))
            .unwrap_or(false);
        if !is_cmd {
            return Err(invalid_argument(
                "the launch script must use the .cmd extension",
            ));
        }
        if target.is_dir() {
            return Err(invalid_argument(format!(
                "{} is a directory; choose a file path",
                target.display()
            )));
        }
        if target.exists() && !request.overwrite {
            return Err(invalid_argument(format!(
                "{} already exists; allow replacing it explicitly",
                target.display()
            )));
        }
        let parent = target
            .parent()
            .ok_or_else(|| invalid_argument("the target path has no parent directory"))?;
        let launcher = std::env::current_exe().map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot resolve the launcher executable: {error}"),
            )
        })?;
        let launcher = std::path::absolute(&launcher).unwrap_or(launcher);
        let data_dir = std::path::absolute(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
        let script = launch_script_text(&launcher, &data_dir, &request.instance_id)?;
        fs::create_dir_all(parent).map_err(|error| storage_error(parent, "create", error))?;

        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|e| storage_error(parent, "create temporary script", e))?;
        temp.write_all(script.as_bytes())
            .map_err(|e| storage_error(&target, "write", e))?;
        publish_export(temp, &target, request.overwrite)?;
        Ok(ExportVersionLaunchScriptResponse {
            target_path: target,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn the_archive_round_trips_through_the_shared_zip_reader() {
        let temp = TempDir::new().unwrap();
        let target = temp.path().join("export.zip");
        let mut writer = StoredArchive::new(File::create(&target).unwrap());
        writer.add_bytes("hello.txt", b"hello world").unwrap();
        let mods = temp.path().join("sample.jar");
        fs::write(&mods, b"jar bytes").unwrap();
        writer.add_file("mods/sample.jar", &mods).unwrap();
        writer.finish().unwrap();

        assert_eq!(
            ylmcl_orchestrator::zip::read_zip_entry(
                &fs::read(&target).unwrap(),
                "hello.txt",
                usize::MAX
            )
            .unwrap(),
            b"hello world"
        );
        assert_eq!(
            ylmcl_orchestrator::zip::read_zip_entry(
                &fs::read(&target).unwrap(),
                "mods/sample.jar",
                usize::MAX
            )
            .unwrap(),
            b"jar bytes"
        );
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32fast::hash(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32fast::hash(b""), 0);
    }

    #[test]
    fn zip_names_are_forward_slashed_and_relative() {
        let name = zip_name(Path::new("config").join("sub").join("file.txt").as_path());
        assert_eq!(name, "config/sub/file.txt");
    }
}
