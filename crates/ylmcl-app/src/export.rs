//! Basic version ZIP export.
//!
//! One archive: a manifest with the version's game/loader facts, the enabled
//! Mods, and the `config/` tree. Worlds, saves, logs, caches and launcher state
//! are never included. The archive is written uncompressed (stored) with a
//! minimal ZIP writer, then published by one rename in the chosen directory.

use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use ylmcl_contract::{
    CommandError, ErrorCode, ExportVersionLaunchScriptRequest, ExportVersionLaunchScriptResponse,
    ExportVersionZipRequest, ExportVersionZipResponse, LocalModRow, ResourceReceipt,
    EXPORT_ENTRY_LIMIT, EXPORT_MANIFEST_ENTRY, EXPORT_TOTAL_LIMIT_BYTES,
};

use crate::{resource_install, AppService};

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

use crc32fast::hash as crc32;

struct ZipEntry {
    name: String,
    crc: u32,
    size: u32,
    offset: u32,
}

/// Stored-ZIP writer. Entry sizes are bounded by the export limits below, so a
/// 32-bit size field is sufficient; no zip64 branch is reachable.
struct ZipWriter {
    file: File,
    entries: Vec<ZipEntry>,
    bytes: u64,
}

impl ZipWriter {
    fn new(file: File) -> Self {
        Self {
            file,
            entries: Vec::new(),
            bytes: 0,
        }
    }

    fn add_bytes(&mut self, name: &str, data: &[u8]) -> Result<(), CommandError> {
        let crc = crc32(data);
        self.add_entry_header(name, data.len() as u32, crc)?;
        self.file
            .write_all(data)
            .map_err(|error| storage_error(Path::new(name), "write", error))?;
        self.bytes += data.len() as u64;
        Ok(())
    }

    /// Stream one file into the archive while computing its CRC in 64 KiB
    /// chunks, so a large Mod is not loaded into memory twice.
    fn add_file(&mut self, name: &str, path: &Path) -> Result<(), CommandError> {
        let mut source = File::open(path).map_err(|error| storage_error(path, "read", error))?;
        let size = source
            .metadata()
            .map_err(|error| storage_error(path, "read", error))?
            .len();
        if size > u32::MAX as u64 {
            return Err(invalid_argument(format!(
                "{} is larger than 4 GiB; it cannot be stored in this basic archive",
                path.display()
            )));
        }
        let offset = self
            .file
            .stream_position()
            .map_err(|error| storage_error(path, "write", error))? as u32;
        // Reserve the local header, write data, then patch the CRC and sizes.
        let header = local_header(name, size as u32, 0);
        self.file
            .write_all(&header)
            .map_err(|error| storage_error(path, "write", error))?;
        let mut crc = crc32fast::Hasher::new();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut written = 0u64;
        loop {
            let read = source
                .read(&mut buffer)
                .map_err(|error| storage_error(path, "read", error))?;
            if read == 0 {
                break;
            }
            let chunk = &buffer[..read];
            crc.update(chunk);
            self.file
                .write_all(chunk)
                .map_err(|error| storage_error(path, "write", error))?;
            written += read as u64;
        }
        if written != size {
            return Err(invalid_argument(format!(
                "{} changed while exporting ({written} bytes read, {size} expected)",
                path.display()
            )));
        }
        let crc = crc.finalize();
        self.file
            .seek(std::io::SeekFrom::Start(offset as u64))
            .and_then(|_| self.file.write_all(&local_header(name, size as u32, crc)))
            .and_then(|_| {
                self.file.seek(std::io::SeekFrom::Start(
                    offset as u64 + 30 + name.len() as u64 + size,
                ))
            })
            .map_err(|error| storage_error(path, "write", error))?;
        self.entries.push(ZipEntry {
            name: name.to_string(),
            crc,
            size: size as u32,
            offset,
        });
        self.bytes += written;
        Ok(())
    }

    fn add_entry_header(&mut self, name: &str, size: u32, crc: u32) -> Result<(), CommandError> {
        let offset = self
            .file
            .stream_position()
            .map_err(|error| storage_error(Path::new(name), "write", error))?
            as u32;
        self.file
            .write_all(&local_header(name, size, crc))
            .map_err(|error| storage_error(Path::new(name), "write", error))?;
        self.entries.push(ZipEntry {
            name: name.to_string(),
            crc,
            size,
            offset,
        });
        Ok(())
    }

    fn finish(mut self) -> Result<u64, CommandError> {
        let directory_offset = self
            .file
            .stream_position()
            .map_err(|error| storage_error(Path::new("<zip>"), "write", error))?
            as u32;
        for entry in &self.entries {
            self.file
                .write_all(&central_header(entry))
                .map_err(|error| storage_error(Path::new("<zip>"), "write", error))?;
        }
        let directory_size = self
            .file
            .stream_position()
            .map_err(|error| storage_error(Path::new("<zip>"), "write", error))?
            as u32
            - directory_offset;
        let mut end = Vec::new();
        end.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        end.extend_from_slice(&0u16.to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        end.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        end.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        end.extend_from_slice(&directory_size.to_le_bytes());
        end.extend_from_slice(&directory_offset.to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        self.file
            .write_all(&end)
            .map_err(|error| storage_error(Path::new("<zip>"), "write", error))?;
        self.file
            .flush()
            .map_err(|error| storage_error(Path::new("<zip>"), "flush", error))?;
        Ok(self.bytes)
    }
}

fn local_header(name: &str, size: u32, crc: u32) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
    header.extend_from_slice(&20u16.to_le_bytes());
    header.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
    header.extend_from_slice(&0u16.to_le_bytes()); // stored
    header.extend_from_slice(&0u16.to_le_bytes()); // time
    header.extend_from_slice(&0x0021u16.to_le_bytes()); // 1980-01-01
    header.extend_from_slice(&crc.to_le_bytes());
    header.extend_from_slice(&size.to_le_bytes());
    header.extend_from_slice(&size.to_le_bytes());
    header.extend_from_slice(&(name.len() as u16).to_le_bytes());
    header.extend_from_slice(&0u16.to_le_bytes());
    header.extend_from_slice(name.as_bytes());
    header
}

fn central_header(entry: &ZipEntry) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
    header.extend_from_slice(&20u16.to_le_bytes()); // version made by
    header.extend_from_slice(&20u16.to_le_bytes()); // version needed
    header.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
    header.extend_from_slice(&0u16.to_le_bytes()); // stored
    header.extend_from_slice(&0u16.to_le_bytes()); // time
    header.extend_from_slice(&0x0021u16.to_le_bytes()); // date
    header.extend_from_slice(&entry.crc.to_le_bytes());
    header.extend_from_slice(&entry.size.to_le_bytes());
    header.extend_from_slice(&entry.size.to_le_bytes());
    header.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
    header.extend_from_slice(&0u16.to_le_bytes()); // extra
    header.extend_from_slice(&0u16.to_le_bytes()); // comment
    header.extend_from_slice(&0u16.to_le_bytes()); // disk
    header.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    header.extend_from_slice(&0u32.to_le_bytes()); // external attrs
    header.extend_from_slice(&entry.offset.to_le_bytes());
    header.extend_from_slice(entry.name.as_bytes());
    header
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
    relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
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
        temp.persist(target)
    } else {
        temp.persist_noclobber(target)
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
        let mut writer = ZipWriter::new(
            temp.reopen()
                .map_err(|e| storage_error(parent, "open temporary export", e))?,
        );
        writer.add_bytes(EXPORT_MANIFEST_ENTRY, &manifest)?;
        for (name, path) in &files {
            let size = fs::metadata(path)
                .map_err(|e| storage_error(path, "stat export file", e))?
                .len();
            if writer.bytes.saturating_add(size) > EXPORT_TOTAL_LIMIT_BYTES {
                return Err(invalid_argument(format!(
                    "the export exceeds the {EXPORT_TOTAL_LIMIT_BYTES} byte limit at {}",
                    path.display()
                )));
            }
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
        let mut writer = ZipWriter::new(File::create(&target).unwrap());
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
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn zip_names_are_forward_slashed_and_relative() {
        let name = zip_name(Path::new("config").join("sub").join("file.txt").as_path());
        assert_eq!(name, "config/sub/file.txt");
    }
}
