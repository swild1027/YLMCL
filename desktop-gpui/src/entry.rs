//! Explicit profiles for native entries, except an opt-in preview package.
//! Generated game scripts never fall back to GUI startup or preview data.
use std::{
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
};

const PREVIEW_MARKER: &str = "ylmcl-preview-profile.txt";
const PREVIEW_TOKEN: &[u8] = b"YLMCL_PREVIEW_PROFILE_V1";
const PREVIEW_DIRECTORY: &str = "preview-data";

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    Player,
    Operator,
    Instance(String),
    Restore(String),
}

pub struct Startup {
    pub data: PathBuf,
    pub mode: Mode,
    pub preview: bool,
}

pub fn startup(args: impl IntoIterator<Item = OsString>, executable: &Path) -> Result<Startup, String> {
    let mut args = args.into_iter().peekable();
    if args.peek().is_none() {
        let data = preview_path(executable)
            .map_err(|error| format!("无法使用试用资料：{error}"))?
            .ok_or("原生启动器必须显式指定绝对资料目录")?;
        return Ok(Startup { data, mode: Mode::Player, preview: true });
    }

    let (data, mode) = parse(args)?;
    // The session supervisor restores with an explicit profile. Retain the
    // preview restrictions if this is the very same isolated directory.
    let preview = if matches!(mode, Mode::Instance(_))
        || data.file_name().is_none_or(|name| name != PREVIEW_DIRECTORY)
    {
        false
    } else {
        preview_path(executable)
            .ok()
            .flatten()
            .is_some_and(|preview| {
                data == preview
                    || std::fs::canonicalize(&data)
                        .ok()
                        .zip(std::fs::canonicalize(&preview).ok())
                        .is_some_and(|(data, preview)| data == preview)
            })
    };
    Ok(Startup { data, mode, preview })
}

fn preview_path(executable: &Path) -> io::Result<Option<PathBuf>> {
    let Some(directory) = executable.parent().filter(|dir| dir.is_absolute()) else {
        return Ok(None);
    };
    let marker = match std::fs::File::open(directory.join(PREVIEW_MARKER)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut token = Vec::new();
    marker.take(PREVIEW_TOKEN.len() as u64 + 1).read_to_end(&mut token)?;
    if token != PREVIEW_TOKEN {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "试用包标记无效，请重新解压完整候选包"));
    }

    let profile = directory.join(PREVIEW_DIRECTORY);
    match std::fs::symlink_metadata(&profile) {
        Ok(metadata) => {
            let resolved = std::fs::canonicalize(&profile)?;
            let expected = std::fs::canonicalize(directory)?.join(PREVIEW_DIRECTORY);
            if !metadata.is_dir() || resolved != expected {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "试用资料必须是程序旁的 preview-data 普通文件夹"));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(Some(profile))
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(PathBuf, Mode), String> {
    let mut iter = args.into_iter();
    let mut data = None;
    let mut mode = Mode::Player;
    while let Some(arg) = iter.next() {
        if arg == "--server-console" {
            if mode != Mode::Player {
                return Err("不能同时指定多个启动方式。".into());
            }
            mode = Mode::Operator;
            continue;
        }
        if let Some(instance) = arg
            .to_str()
            .and_then(|a| a.strip_prefix("--launch-instance="))
        {
            if mode != Mode::Player || instance.trim().is_empty() {
                return Err("必须指定一个非空、唯一的启动实例 ID。".into());
            }
            mode = Mode::Instance(instance.to_owned());
            continue;
        }
        if arg == "--restore-session" {
            let id=iter.next().and_then(|value|value.into_string().ok()).ok_or("缺少恢复会话编号")?;
            if mode != Mode::Player || !id.starts_with("s-") || id.len()>96 ||
                !id.bytes().all(|ch|ch.is_ascii_alphanumeric() || matches!(ch,b'-'|b'_')) {
                return Err("无效的恢复会话编号".into());
            }
            mode=Mode::Restore(id);
            continue;
        }
        let path = if arg == "--data-dir" {
            PathBuf::from(iter.next().ok_or("缺少资料目录")?)
        } else if let Some(path) = arg.to_str().and_then(|a| a.strip_prefix("--data-dir=")) {
            PathBuf::from(path)
        } else {
            return Err(
                "用法：ylmcl-gpui [--server-console | --launch-instance=<实例 ID>] --data-dir <资料目录的绝对路径>".into(),
            );
        };
        if !path.is_absolute() || data.is_some() {
            return Err("需要一个不重复的绝对资料目录".into());
        }
        data = Some(path);
    }
    Ok((data.ok_or("原生启动器必须显式指定绝对资料目录")?, mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_only_uses_a_marked_adjacent_preview_profile() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("ylmcl-gpui.exe");
        assert!(startup([], &executable).is_err());
        std::fs::write(root.path().join(PREVIEW_MARKER), PREVIEW_TOKEN).unwrap();
        let opened = startup([], &executable).unwrap();
        assert_eq!(opened.mode, Mode::Player);
        assert_eq!(opened.data, root.path().join(PREVIEW_DIRECTORY));
        assert!(opened.preview);
        assert!(!opened.data.exists(), "argument resolution does not create data");
        let restored = startup([
            OsString::from("--data-dir"),
            opened.data.into_os_string(),
            OsString::from("--restore-session"),
            OsString::from("s-probe"),
        ], &executable).unwrap();
        assert!(restored.preview);
        assert_eq!(restored.mode, Mode::Restore("s-probe".into()));
        assert!(startup([OsString::from("--launch-instance=game")], &executable).is_err());
        assert!(startup([OsString::from("--server-console")], &executable).is_err());
    }

    #[test]
    fn malformed_preview_package_does_not_override_an_explicit_profile() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("ylmcl-gpui.exe");
        std::fs::write(root.path().join(PREVIEW_MARKER), b"wrong").unwrap();
        assert!(startup([], &executable).is_err());
        let explicit = root.path().join("separate-data");
        let opened = startup([
            OsString::from("--data-dir"),
            explicit.clone().into_os_string(),
        ], &executable).unwrap();
        assert_eq!(opened.data, explicit);
        assert!(!opened.preview);
    }

    #[test]
    fn desktop_shortcuts_require_explicit_profile() {
        let d = std::env::temp_dir();
        assert_eq!(
            parse([
                OsString::from("--server-console"),
                OsString::from(format!("--data-dir={}", d.display()))
            ])
            .unwrap(),
            (d.clone(), Mode::Operator)
        );
        assert_eq!(
            parse([OsString::from("--data-dir"), d.clone().into_os_string()]).unwrap(),
            (d.clone(), Mode::Player)
        );
        assert_eq!(
            parse([
                OsString::from("--launch-instance=local-1"),
                OsString::from("--data-dir"),
                d.into_os_string()
            ])
            .unwrap(),
            (std::env::temp_dir(), Mode::Instance("local-1".into()))
        );
    }

    #[test]
    fn script_mode_rejects_ambiguous_or_incomplete_arguments() {
        let d = format!("--data-dir={}", std::env::temp_dir().display());
        for args in [
            vec!["--server-console"],
            vec!["--launch-instance=local-1"],
            vec!["--data-dir", "relative"],
            vec!["--unexpected", &d],
            vec!["--launch-instance", "local-1", &d],
            vec!["--launch-instance=", &d],
            vec!["--launch-instance=local-1", "--launch-instance=local-2", &d],
            vec!["--server-console", "--launch-instance=local-1", &d],
            vec!["--launch-instance=local-1", "--server-console", &d],
            vec![&d, "--launch-instance=local-1", &d],
        ] {
            assert!(parse(args.iter().map(OsString::from)).is_err(), "{args:?}");
        }
    }
}
