//! Both desktop shortcuts may name an explicit profile. The pilot still has
//! no implicit path into a user's normal launcher installation.
use std::{ffi::OsString, path::PathBuf};
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(PathBuf, bool), String> {
    let mut iter = args.into_iter();
    let mut data = None;
    let mut operator = false;
    while let Some(arg) = iter.next() {
        if arg == "--server-console" {
            if operator {
                return Err("重复的工作区参数".into());
            }
            operator = true;
            continue;
        }
        let path = if arg == "--data-dir" {
            PathBuf::from(iter.next().ok_or("缺少资料目录")?)
        } else if let Some(path) = arg.to_str().and_then(|a| a.strip_prefix("--data-dir=")) {
            PathBuf::from(path)
        } else {
            return Err(
                "用法：ylmcl-gpui [--server-console] --data-dir <独立测试资料的绝对路径>".into(),
            );
        };
        if !path.is_absolute() || data.is_some() {
            return Err("需要一个不重复的绝对资料目录".into());
        }
        data = Some(path);
    }
    Ok((data.ok_or("原生样板必须显式指定独立资料目录")?, operator))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operator_shortcut_requires_explicit_profile() {
        let d = std::env::temp_dir();
        assert_eq!(
            parse([
                OsString::from("--server-console"),
                OsString::from(format!("--data-dir={}", d.display()))
            ])
            .unwrap(),
            (d.clone(), true)
        );
        assert_eq!(
            parse([OsString::from("--data-dir"), d.clone().into_os_string()]).unwrap(),
            (d, false)
        );
        for args in [
            vec!["--server-console"],
            vec!["--data-dir", "relative"],
            vec!["--unexpected"],
        ] {
            assert!(parse(args.into_iter().map(OsString::from)).is_err())
        }
    }
}
