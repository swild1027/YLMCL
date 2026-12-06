//! Every native entry requires an explicit profile. A generated script invokes
//! the independent, windowless launch mode and never falls back to GUI startup.
use std::{ffi::OsString, path::PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    Player,
    Operator,
    Instance(String),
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
