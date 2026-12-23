use crate::error::{PlanError, PlanResult};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn get_str(value: &Value, key: &str) -> String {
    get_str_opt(value, key).unwrap_or_default()
}

pub(crate) fn get_str_opt(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

pub(crate) fn get_bool(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn args_array(arguments: Option<&Value>, key: &str) -> Vec<Value> {
    arguments
        .and_then(|v| v.get(key))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn path_string(path: &Path) -> String {
    crate::jvm::argument_path(path)
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn read_json(path: &Path) -> PlanResult<Value> {
    let bytes = fs::read(path).map_err(|error| PlanError::VersionJsonRead {
        path: path.display().to_string(),
        reason: error.to_string(),
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('﻿');
    serde_json::from_str(text).map_err(|error| PlanError::VersionJsonParse {
        path: path.display().to_string(),
        reason: error.to_string(),
    })
}

pub(crate) fn has_own_client(json: &Value) -> bool {
    json.get("downloads")
        .and_then(|d| d.get("client"))
        .map(|v| v.is_object())
        .unwrap_or(false)
}

pub(crate) fn get_java_major(json: &Value) -> i32 {
    json.get("javaVersion")
        .and_then(|v| v.get("majorVersion"))
        .and_then(Value::as_i64)
        .unwrap_or(0) as i32
}

// ARCH(JAVA-LEGACY): only a fallback for metadata without javaVersion.
// New/special version adapters must declare requirements; do not grow this
// prefix list into the authoritative compatibility registry.
pub(crate) fn legacy_java_major(id: &str) -> i32 {
    let id = id.to_lowercase();
    if id.starts_with("1.17") {
        16
    } else if id.starts_with("1.18") || id.starts_with("1.19") || id.starts_with("1.20") {
        17
    } else if id.starts_with("1.21") {
        21
    } else if id.starts_with("26.") || id.starts_with("27.") || id.starts_with("28.") {
        25
    } else if id.starts_with("1.") {
        8
    } else {
        21
    }
}

pub(crate) fn assets_index_name(asset_index: Option<&Value>, assets: &str) -> String {
    let value = asset_index
        .and_then(|value| value.get("id"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(assets);
    if value.is_empty() {
        "legacy".to_string()
    } else {
        value.to_string()
    }
}

pub fn offline_uuid(player_name: &str) -> String {
    let name = if player_name.is_empty() {
        "Steve"
    } else {
        player_name
    };
    let digest = md5::compute(format!("OfflinePlayer:{name}").as_bytes());
    let mut bytes = digest.0;
    bytes[6] = (bytes[6] & 0x0F) | 0x30;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub fn safe_name(name: &str) -> String {
    if name.is_empty() {
        return "unnamed".to_string();
    }
    let mut result = String::with_capacity(name.len());
    for c in name.chars() {
        let invalid =
            matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 32;
        result.push(if invalid { '_' } else { c });
    }
    let mut trimmed = result.trim().trim_end_matches('.').to_string();
    if trimmed.is_empty() {
        trimmed = "unnamed".to_string();
    }
    if trimmed.chars().count() > 90 {
        trimmed = trimmed.chars().take(90).collect();
    }
    trimmed
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeRelativePath(String);

impl SafeRelativePath {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, PlanError> {
        let value = value.as_ref();
        if value.is_empty() {
            return Err(unsafe_path(value, "空路径"));
        }
        if value.chars().any(|c| c == '\0' || (c as u32) < 32) {
            return Err(unsafe_path(value, "包含控制字符"));
        }
        if value.starts_with('/') || value.starts_with('\\') {
            return Err(unsafe_path(value, "绝对路径或 UNC 路径"));
        }
        if value.len() >= 2 {
            let bytes = value.as_bytes();
            if bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
                return Err(unsafe_path(value, "带盘符的路径"));
            }
        }
        if value.contains('\\') {
            return Err(unsafe_path(value, "必须使用 / 分隔符"));
        }
        for part in value.split('/') {
            if part.is_empty() {
                return Err(unsafe_path(value, "包含空路径段"));
            }
            if part == "." || part == ".." {
                return Err(unsafe_path(value, "包含 . 或 .. 路径段"));
            }
            if part.starts_with(' ') || part.ends_with(' ') || part.ends_with('.') {
                return Err(unsafe_path(value, "路径段以空格开头/结尾或以点结尾"));
            }
            if part
                .chars()
                .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
            {
                return Err(unsafe_path(value, "包含 Windows 非法字符"));
            }
            if is_windows_reserved(part) {
                return Err(unsafe_path(value, "包含 Windows 保留名称"));
            }
        }
        if value.len() > 240 {
            return Err(unsafe_path(value, "路径过长"));
        }
        Ok(SafeRelativePath(value.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn join_to(&self, base: &Path) -> PathBuf {
        base.join(self.0.replace('/', std::path::MAIN_SEPARATOR_STR))
    }
}

fn unsafe_path(value: &str, reason: &str) -> PlanError {
    PlanError::UnsafePath {
        value: value.to_string(),
        reason: reason.to_string(),
    }
}

/// Reject device aliases in cross-platform file names before joining a path.
/// Check a borrowed stem even on a non-Windows host (e.g. preparing an export).
pub fn is_windows_reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|d| stem.eq_ignore_ascii_case(d))
    {
        return true;
    }
    let Some((prefix, n)) = stem.split_at_checked(3) else {
        return false;
    };
    (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
        && (matches!(n.as_bytes(), [b'0'..=b'9']) || matches!(n, "¹" | "²" | "³"))
}

#[cfg(test)]
mod tests {
    use super::is_windows_reserved;
    #[test]
    fn devices_include_aliases_but_not_ordinary_file_names() {
        for name in [
            "aux",
            "COM1.zip",
            "lPt³.zip",
            "conout$",
            "com0",
            "con .jar",
            "NUL.txt",
        ] {
            assert!(is_windows_reserved(name));
        }
        for name in [
            "a",
            "中文世界",
            "🎲",
            "community",
            "com10",
            "aux1",
            "normal.com1",
        ] {
            assert!(!is_windows_reserved(name));
        }
    }
}
