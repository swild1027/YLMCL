//! Headless desktop entry for generated per-version launch scripts.
use std::io;
use ylmcl_contract::LaunchRequest;

fn launch_target(args: &[String]) -> io::Result<Option<&str>> {
    let mut target = None;
    for arg in args {
        if arg == "--launch-instance" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "使用 --launch-instance=<实例 ID> 指定版本。",
            ));
        }
        if let Some(id) = arg.strip_prefix("--launch-instance=") {
            if id.trim().is_empty() || target.replace(id).is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "必须指定一个有效的启动实例 ID。",
                ));
            }
        }
    }
    Ok(target)
}

pub fn launch_from_args(args: Vec<String>) -> Result<Option<i32>, Box<dyn std::error::Error>> {
    let Some(target) = launch_target(&args)?.map(str::to_owned) else {
        return Ok(None);
    };
    let data_dir = crate::resolve_shell_data_dir(args)?;
    let service = crate::create_shell_service(&data_dir)?;
    let mut request = LaunchRequest::for_instance(target);
    request.account_id = service.accounts()?.selected_account_id;
    // The headless process owns supervision until the game exits.
    request.wait = true;
    let report = tauri::async_runtime::block_on(service.launch(request))?;
    let code = report
        .exit_code
        .ok_or_else(|| io::Error::other("未能取得游戏进程退出状态。"))?;
    println!(
        "YLMCL：{}（PID {}）已退出，退出码 {}。",
        report.version, report.pid, code
    );
    Ok(Some(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_argument_is_optional_and_unambiguous() {
        let parse = |args: &[&str]| {
            let args = args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
            launch_target(&args).map(|target| target.map(str::to_owned))
        };
        assert_eq!(parse(&["--data-dir=C:/data"]).unwrap(), None);
        assert_eq!(
            parse(&["--launch-instance=local-1", "--data-dir=C:/data"])
                .unwrap()
                .as_deref(),
            Some("local-1")
        );
        assert!(parse(&["--launch-instance"]).is_err());
        assert!(parse(&["--launch-instance="]).is_err());
        assert!(parse(&["--launch-instance=local-1", "--launch-instance=local-2"]).is_err());
    }
}
