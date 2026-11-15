use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
};
use winreg::{enums::*, RegKey};
use ylmcl_contract::CommandError;

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

fn visit_children(key: &str, mut visit: impl FnMut(&str, RegKey)) {
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let hive = RegKey::predef(hive);
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(parent) = hive.open_subkey_with_flags(key, KEY_READ | view) else {
                continue;
            };
            for name in parent.enum_keys().flatten() {
                if let Ok(child) = parent.open_subkey_with_flags(&name, KEY_READ | view) {
                    visit(&name, child);
                }
            }
        }
    }
}

fn install_location(entry: &RegKey) -> Option<PathBuf> {
    let path = PathBuf::from(entry.get_value::<String, _>("InstallLocation").ok()?);
    path.is_absolute().then_some(path)
}

pub(crate) fn registered_homes() -> Vec<PathBuf> {
    let mut homes = Vec::new();
    for key in [
        "Java Runtime Environment",
        "Java Development Kit",
        "JRE",
        "JDK",
    ] {
        visit_children(&format!(r"SOFTWARE\JavaSoft\{key}"), |_, entry| {
            if let Ok(home) = entry.get_value::<String, _>("JavaHome") {
                let home = PathBuf::from(home);
                if home.is_absolute() {
                    homes.push(home);
                }
            }
        });
    }
    visit_children(UNINSTALL, |_, entry| {
        if let Some(root) = install_location(&entry) {
            if root.join("bin/java.exe").is_file() && root.join("release").is_file() {
                homes.push(root);
            }
        }
    });
    homes
}

pub(crate) fn uninstall_registered(root: &Path) -> Result<bool, CommandError> {
    let root = crate::java::key(root);
    let mut entries = std::collections::BTreeSet::new();
    let mut owner = None;
    visit_children(UNINSTALL, |id, entry| {
        let Some(location) = install_location(&entry).map(|location| crate::java::key(&location))
        else {
            return;
        };
        if !root.starts_with(&location) || location.parent().is_none() {
            return;
        }
        let name = entry
            .get_value::<String, _>("DisplayName")
            .unwrap_or_default();
        let label = name.to_ascii_lowercase();
        let is_java = [
            "java", "jdk", "jre", "temurin", "openjdk", "zulu", "corretto", "liberica", "semeru",
        ]
        .iter()
        .any(|word| {
            label
                .split(|ch: char| !ch.is_alphanumeric())
                .any(|part| part == *word)
        });
        if location == root && is_java {
            let msi = entry.get_value::<u32, _>("WindowsInstaller").ok() == Some(1);
            let command = entry.get_value::<String, _>("UninstallString").ok();
            entries.insert((id.to_ascii_uppercase(), msi, command));
        } else if !name.is_empty() {
            owner = Some(name);
        }
    });
    if entries.is_empty() {
        return if let Some(owner) = owner {
            Err(CommandError::invalid_argument(format!(
                "此 Java 属于「{owner}」，请通过该应用卸载。"
            )))
        } else {
            Ok(false)
        };
    }
    let cannot_uninstall = || {
        CommandError::invalid_argument(
            "无法唯一确认原卸载程序，请在 Windows 的「已安装的应用」中卸载此 Java。",
        )
    };
    if entries.len() != 1 {
        return Err(cannot_uninstall());
    }
    let (id, msi, registration) = entries.into_iter().next().unwrap();
    let mut command = if msi && product_code(&id) {
        let mut command = Command::new(
            system_directory()
                .map_err(crate::java::error)?
                .join("msiexec.exe"),
        );
        command.args(["/x", &id, "/norestart"]);
        command
    } else {
        let program = registration
            .as_deref()
            .and_then(|text| {
                let text = text.trim();
                let text = text
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(text);
                let path = Path::new(text);
                if !path.is_absolute() || !path.extension()?.eq_ignore_ascii_case("exe") {
                    return None;
                }
                std::fs::canonicalize(path).ok().filter(|path| {
                    crate::java::key(path).starts_with(&root)
                        && path.is_file()
                        && !path.file_name().is_some_and(|name| {
                            name.eq_ignore_ascii_case("java.exe")
                                || name.eq_ignore_ascii_case("javaw.exe")
                        })
                })
            })
            .ok_or_else(cannot_uninstall)?;
        Command::new(program)
    };
    let status = command.status().map_err(crate::java::error)?;
    if status.success() || status.code() == Some(3010) {
        Ok(true)
    } else {
        Err(crate::java::error(format!("卸载程序退出 {status}")))
    }
}

fn product_code(id: &str) -> bool {
    let Some(id) = id.strip_prefix('{').and_then(|id| id.strip_suffix('}')) else {
        return false;
    };
    id.len() == 36
        && id.bytes().enumerate().all(|(i, ch)| {
            if [8, 13, 18, 23].contains(&i) {
                ch == b'-'
            } else {
                ch.is_ascii_hexdigit()
            }
        })
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

fn system_directory() -> std::io::Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 || len as usize >= buffer.len() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(OsString::from_wide(&buffer[..len as usize]).into())
}
